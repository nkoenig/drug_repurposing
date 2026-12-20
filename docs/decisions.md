# Decision log

Append-only. Each entry records what was decided, when, why, and what would reverse it. The reason v0.1 needed a rewrite rather than an edit is that its assumptions were never recorded next to their evidence.

---

## D-001 — Scope: internal research tool
**2026-10-09 · Status: active**

No external deliverable, no hosted UI, no patient-facing output. CLI and notebook-equivalent plus report export is sufficient.

**Why:** the platform's claims need to survive measurement before anyone outside sees them.

**Reverses if:** the ADSS1 Foundation or LGS cohort work starts needing a review workflow and access control. That is a v2 concern.

---

## D-002 — Build literature and measured-signature engines before the paralog engine
**2026-10-09 · Status: active**

Phase 1 builds Engine L and Engine S. Paralog scoring with all seven dimensions is Phase 2.

**Why:** both leads this project has actually produced came from a measured screen in the right cell type (Rarebase NGN2 neurons, allopurinol 2.53-fold, q=0.059) or a specific paper (Cheng 2022, antibody-verified to ADSS2). In both cases the five-tier database mining of v0.1's Stage 4 returned cytotoxic noise. v0.1's build order contradicted its own evidence.

**Note:** this does not demote paralog compensation. It relocates it — the paralog frame picks the *target gene*, which is Layer 1's job; finding the *compound* is Layer 2's.

**Reverses if:** Engine L fails its week-one test (give it `CDKL2` and `ADSS2` cold; does it return Silvestre/Khanal 2024 and Cheng 2022 unprompted?).

---

## D-003 — Consume Every Cure MATRIX as data, do not build on their framework
**2026-10-09 · Status: active**

Download `matrix-scores` and `indications-list` from HuggingFace. No dependency on their Kedro/Spark/Neo4j stack.

**Why:** 39.5M drug×disease scores and 2,780 curated pairs, CC-BY, one download. Rebuilding an all-pairs KG scorer would duplicate a well-funded effort while adding nothing we are differentiated on.

**Reverses if:** we want deep interoperability or a formal collaboration — they are ARPA-H funded for 20 preclinical and 10 clinical programs and run an internal AI-agents effort, and paralog compensation is a gap in their coverage.

---

## D-004 — Measurable benchmark with negatives, from day one
**2026-10-09 · Status: active**

The benchmark harness is a Phase 1 component, not a Phase 3 one. ≥20 positives from Every Cure's indications list, ORDON for negatives, MATRIX as the baseline arm.

**Why:** without negatives, predictions correlate with training frequency at ρ≈0.61 and models rank hub drugs (KG-Bench). A system that never declines cannot be scored. The differentiating result we want — *pairs the mechanistic route recovers that MATRIX ranks poorly* — costs one download plus a join.

**Constraint recorded here so it is not forgotten:** the n=9 pilot enters as a positive label with its effect size explicitly marked unusable as a training target. Uncontrolled, open-label, caregiver-reported diaries.

---

## D-005 — Rust, with exactly two Python boundaries
**2026-10-09 · Status: active**

Platform code in Rust. Python confined to `txgnn/` (pinned, legacy, file-contract interface), `sidecar/paperqa/`, and clearly-marked one-off probes.

**Why:** the workload is typed data plumbing, HTTP clients, large columnar files and deterministic scoring — not model training. More importantly, the evidence contract becomes a compile-time guarantee rather than a code-review convention: `Provenance::Inferred` with no transition to `Primary`, a `MeasuredEffect` that cannot exist without an effect size and source, a `GeneRef` carrying an accession rather than a symbol string. Those map directly onto the two documented failure modes in this project's source material.

**Accepted cost:** no notebooks for exploratory work. Mitigated by the `duckdb` CLI against Parquet outputs and by every CLI subcommand dumping a tidy CSV.

**Reverses if:** the Phase 3 learnable ranker needs a real training stack — though for a weighted linear scorer over a few dozen features, `burn` or `candle` likely suffices.

---

## D-006 — Drop Postgres, Docker Compose, Prefect and Kedro
**2026-10-09 · Status: active**

SQLite via `sqlx` for the evidence store; DuckDB/polars over Parquet for bulk; a `tokio` task graph for orchestration.

**Why:** single-user internal tool. One binary and a data directory. The task graph with a content-addressed cache keyed on `(source, query, date)` gives the query-date provenance requirement for free rather than as a bolt-on.

**Reverses if:** the LGS cohort work makes this multi-user. `sqlx` keeps the Postgres migration cheap.

---

## D-007 — Engine K is a symptomatic baseline, never a mechanistic proposer
**2026-10-09 · Status: active · evidence-backed**

Knowledge-graph output may fill only the formulary-baseline and contraindication roles, tier "computational prediction." It is barred from filling slot 2.

**Why:** measured, not assumed. TxGNN ranks allopurinol #7,077/7,957 on the CDKL5 node and metformin #7,408/7,957 on the ADSS1 node — bottom decile on two structurally different nodes, one fragmented and gene-less, one clean with a real gene edge. The miss survives both, so it is structural: no knowledge graph encodes "upregulates a functional paralog." Both runs filed as validation entries #1 and #2.

**What it does do well:** recovers standard ASMs for CDKL5, Pompe/Duchenne therapies and steroids for the myopathy, and correctly flagged succinylcholine as contraindicated in myopathy (#4).

---

## D-008 — Gene symbol history is part of isoform resolution
**2026-10-17 · Status: active**

`GeneRef` resolves to a stable accession. Symbol-string matching is input handling, never identity. Lookups against pre-2021 sources must try historical symbols.

**Why:** HGNC renamed `ADSS`→`ADSS2` and `ADSSL1`→`ADSS1`. A modern-symbol lookup against a 2017 file returns nothing, and **the failure looks like absence rather than error** — the most dangerous shape a bug can take in this system. Same class as the original ADSS antibody-immunogen problem, which is already the canonical Layer 3 rule.

---

## D-009 — L1000 has three measurement tiers, not two
**2026-10-17 · Status: active · evidence-backed**

Engine S records landmark / BING / weakly-imputed, and the tier travels with the evidence record.

**Why:** `pr_is_lm=1` is the 978 directly measured genes, but `pr_is_bing=1` marks the larger "best inferred" set the Broad considers well supported. `lm=0, bing=1` is usable with tier-flagging; `lm=0, bing=0` is noise. The earlier architecture treated this as binary, which would have thrown away usable signal or kept unusable signal depending on which way we rounded.

**Measured 2026-10-17** from `GSE92742_Broad_LINCS_gene_info.txt.gz` (978/12,328 landmarks, parse verified):

| gene | pr_is_lm | pr_is_bing | consequence |
|---|---|---|---|
| CDKL2 | 0 | 1 | usable at inference tier |
| ADSS2 (filed as `ADSS`, gene 159) | 0 | 1 | usable at inference tier |
| XDH | 0 | 1 | usable at inference tier |
| CDKL5 | 0 | 0 | **not screenable via L1000** — constrains Engine B |

`ADSSL1`/`ADSS1` is absent from the L1000 gene space entirely. D-008 in action: the modern symbols match nothing in this file.

**Correction this forces:** the ADSS1 cytotoxic-noise result was previously attributed to imputation. ADSS2 is BING, so that explanation was wrong. The cause was the open Enrichr route returning signature membership rather than fold-change and q-values, plus no muscle cell line. Register for the full clue.io API.

---

## D-010 — Abstention is a first-class verdict, not a separate report type
**2026-10-17 · Status: active**

Every case produces one report with a verdict field. Negatives run the same pipeline. The "what would change this" section doubles as the proposed-experiment output. Abstention rate is a tracked benchmark metric.

**Why:** a specific abstention is information; a vague one is not. The benchmark needs declines to measure precision against ORDON negatives. And a tool that always produces a candidate is one nobody should trust.

---

## D-011 — Phase 1 core crate: what got encoded, and three rules made stricter than the doc
**2026-10-17 · Status: active**

`dr-core` ships with invariants 1–3 enforced at compile time. Three places where the implementation is deliberately stricter than `ARCHITECTURE.md` specified:

1. **`MeasuredEffect` refuses a weakly-imputed L1000 target at construction.** The doc said tier-flag it; the type refuses it outright. A `bing` target constructs and carries its tier; a `lm=0,bing=0` target (CDKL5) cannot produce an L1000-backed effect at all. Rationale: a flagged-but-present noise value still reaches the ranking layer and still has to be filtered by someone remembering to filter it.
2. **A failed direction check and a prohibitive risk tier block `build()`.** The doc treated these as safety annotations. They are now emission blockers, alongside the four-slot rule — the clozapine-for-epilepsy case fails even with all four slots filled.
3. **`MeasuredEffect` requires a named measurement context.** Not in the doc. "Measured somewhere" is the failure mode this project keeps hitting; an effect with no tissue or cell type attached is not usable as slot-2 evidence.

**Also decided:** Rust edition 2024, `rust-version = 1.85`. **Corrected 2026-11-08:** the code uses let chains, which need Rust 1.88, so 1.85 was never enough. The same day the human moved the project to Rust 1.99: `rust-toolchain.toml` pins 1.99.1, `rust-version` is 1.99, and CI installs 1.99.1. `core` depends only on `chrono`, `serde` and `thiserror` — no async runtime, no database, no HTTP in the crate everything else compiles against. `CaseVerdict` distinguishes `Candidates(vec![])` from `Abstained{..}` because "we found none" and "we did not conclude" are different claims (D-010).

**Reverses if:** a real engine needs to record a noise-tier value for audit rather than discard it. If so, the right fix is a separate `RejectedMeasurement` record, not loosening `MeasuredEffect`.

---

## D-012 — HTTP query cache is a directory tree on disk, not SQLite
**2026-10-18 · Status: active**

`dr_sources::Cache` stores raw responses on the filesystem at `<root>/<source>/<YYYY-MM-DD>/<sha256_prefix>.json` rather than inside the SQLite evidence store. Reading from the cache returns `CachedResponse { body, provenance, from_cache }`, where `provenance` is always `Provenance::Database` stamped with the cache key's query date.

**Why:** the evidence store and the raw HTTP cache are different problems. Raw API payloads want to be inspectable with `cat` and `jq`, diffable across dates, and trivially deletable per-source or per-day without running migrations or touching structured evidence rows. Putting `<source>/<date>/<hash>.json` on disk makes invariant 4 visible in `ls`.

**Reverses if:** directory fan-out or small-file overhead becomes an issue during bulk cohort runs (OQ-3), at which point a single SQLite/redb blob table keyed on `(source, query, date)` can replace the backing store behind the same `Cache` API.

---

## D-013 — PubTator relations are `Database`-tier only; Engine L is a two-step retrieval
**2026-10-18 · Status: active · evidence-backed**

`pubtator::Relation` carries `Provenance::Database`, has no conversion to `Provenance::Primary`, and `Relation::can_fill_compound_to_target_slot()` returns `false` unconditionally. Reaching a citation (and filling slot 2) requires a second call to retrieve the supporting publications.

**Why:** verified against the live PubTator 3 `/relations` API on 2026-10-17/18: relation objects have the shape `{type, source, target, publications}` where **`publications` is an integer count, not a list of PMIDs** (e.g. `{"type":"associate","source":"@GENE_CDKL2","target":"@GENE_CD4","publications":24}`). A relation establishes that a typed directional claim exists in PubTator's index and how many papers support it, but cannot supply a PMID or an effect size. Treating it as a cited claim would violate the scientific honesty rule against unretrieved citations.

**Reverses if:** never for the `/relations` endpoint itself unless NCBI changes the response schema to include PMIDs and extracted values. The follow-up search step is mandatory.

---

## D-014 — Engine L week-one test passed; PubTator upregulation queries must include `positive_correlate` and expand `GeneRef::query_symbols()`
**2026-10-18 · Status: active · evidence-backed**

Engine L's week-one falsification test (`D-002`) passed on live NCBI endpoints, with two concrete rules forced by the data:

1. **Chemical upregulation is indexed under `positive_correlate`, not `stimulate`.** On `@GENE_ADSS2` and `@GENE_ADSS`, `--type stimulate` returns zero hits, and on `@GENE_CDKL2` `stimulate` matches only `@DISEASE_Neoplasms` / `@DISEASE_Neoplasm_Metastasis`. Every chemical→gene upregulation edge (including `@CHEMICAL_Metformin -> @GENE_ADSS` and `@CHEMICAL_imeglimin -> @GENE_ADSS2`) is typed `positive_correlate`. Any Engine L upregulation query that filters only for `stimulate` will miss the literature.
2. **PubTator relation endpoints are symbol-keyed (`@GENE_<SYMBOL>`), so `GeneRef::query_symbols()` must be expanded at query time.** Querying `@GENE_ADSS2` alone misses Cheng et al. 2022 (`PMID:36058289`), which is indexed under `@GENE_ADSS` (rat `Adss`, `NCBIGene:289276`). Expanding `ADSS2` to `["ADSS2", "ADSS"]` (`D-008`) recovers both `@CHEMICAL_Metformin -> @GENE_ADSS` (`PMID:36058289`, Cheng 2022) and `@CHEMICAL_imeglimin -> @GENE_ADSS2` (`PMID:40638403`, Inoue 2025, tagged `NCBIGene:159`).

**Also verified:** PubTator's `/search/` `text_hl` field embeds resolved NCBI Gene IDs inline (`@<m>GENE_ADSS2</m> @GENE_159 @@@ADSS@@@`), which `SearchHit::mentioned_ncbi_genes()` now extracts directly into `Accession::NcbiGene` records for Layer 3 isoform checking.

**Reverses if:** N/A — empirical property of PubTator 3's relation extractor.

---

## D-015 — Layer 1 paralog scoring distinguishes unexecuted assays (`Unscored`) from negative findings (`Scored`)
**2026-10-18 · Status: active · evidence-backed**

In `dr_layer1::paralog`, the 7-dimension scorer (`sequence_similarity`, `structural_similarity`, `substrate_overlap`, `expression_overlap`, `knockout_phenotype_overlap`, `published_compensation`, `functional_redundancy`) averages only over scored dimensions so missing offline tools do not drag scores toward zero (`ARCHITECTURE.md` §3.1b). However, **a dimension is only `Unscored` when the underlying tool or dataset was not executed or has no record for the gene** (e.g., Foldseek binary not run, enAsCas12a CRISPR double-KO CSV not loaded, or no MGI mouse knockout model in Open Targets). When a source **was** queried and returned a negative result — such as 0 co-publications in PubTator 3 `/search/`, or two resolved HGNC records belonging to distinct gene families with no shared EC number — the dimension is `Scored` with a low value (`0.0` for 0 co-publications; `0.10` for distinct family / no shared EC).

**Why:** verified on live Ensembl Compara data for `CDKL5` (`ENSG00000008086`), which returns 26 human paralogs spanning both the `CDKL` family (`CDKL1`–`CDKL4`, HGNC group `1800`) and the broader `CDK` superfamily (`CDK1`–`CDK20`). When "0 co-publications" and "no shared EC/family" were treated as `Unscored`, distant kinases like `CDK5` and `CDK17` had those dimensions removed from their weight denominator and outranked `CDKL2` purely on high brain GTEx TPM. Scoring queried negative findings as `Scored(0.0)` / `Scored(0.10)` while keeping unexecuted assays `Unscored` cleanly ranks `CDKL2` #1 (`0.615`, `Primary PMID:38326557`) and `CDKL1` #2 (`0.552`, `Primary PMID:40088891`) on `cases/cdkl5_n1.yaml`, and `ADSS2` #1 (`0.840`, `Primary PMID:41117143`) on `cases/adss1.yaml`.

**Also verified on live APIs:**
1. **GTEx v8 requires versioned GENCODE v26 IDs** (`ENSG00000138769.10`), whereas HGNC and Ensembl Compara return unversioned Ensembl IDs (`ENSG00000138769`). `dr_sources::gtex` resolves the versioned `gencodeId` via `/api/v2/reference/gene?geneId=<ENSG>` before querying `/api/v2/expression/medianGeneExpression?datasetId=gtex_v8`.
2. **PubTator `/search/` can emit explicit JSON `null` for `title`, `journal`, `authors`, or `text_hl`** on ahead-of-print records (discovered on `@GENE_ADSSL1 AND @GENE_ADSS`). `SearchHit` uses `null_to_default` deserializers on those fields.

**Reverses if:** Foldseek and CRISPR double-KO tables are bundled offline so all 7 dimensions are always present.

---

## D-016 — Layer 2 compound selection architecture and live SigCom LINCS / Open Targets v4 quirks
**2026-10-18 · Status: active · evidence-backed**

`crates/layer2` implements the four Layer 2 engines (`literature`, `signature`, `pathway`, `kg_prior`) with the following design and empirical rules forced by live API testing:

1. **Engine S (`signature.rs`) enforces the L1000 3-tier gate (`D-009`) before any network call and orders candidate symbols with the L1000-matched symbol first (`D-008`).**
   - Verified on live SigCom LINCS (`https://maayanlab.cloud/sigcom-lincs`): `metadata-api/entities` contains **two separate entity UUIDs for human `ADSS2` (`NCBIGene:159`)** — one under the post-2020 symbol `"ADSS2"` (`6786c76c-2436-5533-9bad-863520d49adb`, which returns **0 signatures** in `l1000_cp` `enrich/rank`) and one under the pre-2020 symbol `"ADSS"` (`b0254fc7-ee66-4767-b538-882bfc77007a`, which returns **351,525 up and 341,641 down L1000 signatures**). Stopping on the first entity UUID (`ADSS2`) silently returns zero L1000 signatures. `run_engine_s` therefore prioritizes `l1000_matched_symbol` (`"ADSS"`) first and continues across `target.query_symbols()` whenever `enrich/rank` returns an empty result list.
   - Verified on live SigCom LINCS: `POST /metadata-api/signatures/find` times out (`504 Gateway Time-out`) or returns LoopBack 500 errors, whereas `GET /metadata-api/signatures/<uuid>` returns in `<0.2s` with `pert_name`, `pert_dose`, `pert_time`, `cell_line`, and `tissue`.
   - When no tissue-matched direct measurement (such as the built-in Rarebase Function NGN2 human glutamatergic neuron screen where `Allopurinol` upregulates `CDKL2` 2.53-fold, `q=0.059`) covers a target, Engine S emits a structured `ProposedScreen` specifying the recommended disease-relevant cell model (`Human iPSC-derived NGN2 glutamatergic cortical neurons` or `Human iPSC-derived skeletal myotubes / primary myoblasts`).

2. **Engine L (`literature.rs`) pairs two-step PubTator 3 retrieval with isoform resolution tracking.**
   - Every directional `@CHEMICAL_* -> @GENE_*` edge from `/relations` is resolved via `/search/` into `CitedLiteraturePaper`s (`Provenance::Primary`). Inline `@GENE_<id>` tags in `text_hl` are checked against `target.accession()`: hits matched only via pre-rename symbol `"ADSS"` with a non-human or ambiguous gene tag are marked `isoform_resolved = false` unless backed by a verified primary-paper antibody/isoform audit (such as Cheng 2022 `PMID:36058289`, verified via ABclonal `A6516` -> `P30520` `ADSS2`, and Inoue 2025 `PMID:40638403`).

3. **Engine P (`pathway.rs`) uses Open Targets v4 `drugAndClinicalCandidates` plus curated biochemical cycle partners.**
   - Open Targets Platform v4 removed `Target.knownDrugs`; clinical compounds and mechanisms of action now live under `Target.drugAndClinicalCandidates { count rows { id maxClinicalStage drug { id name drugType maximumClinicalStage mechanismsOfAction { rows { actionType mechanismOfAction } } } } }`.
   - Combining Open Targets protein interactors (`IMPDH1`, `IMPDH2`) with curated biochemical cycle partners (`AMPD1` -> `D-ribose`, `XDH` -> `Allopurinol`/`Febuxostat`/`Oxypurinol`) surfaces both clinical purine-cycle comparators (`D-ribose`, `Allopurinol`) and downstream pathway modulators.

4. **Engine K (`kg_prior.rs`) is structurally barred from Slot 2 (`can_fill_compound_to_target_slot() -> false`) and applies two mandatory artifact filters (`D-001`, `D-005`).**
   - Across the 7,957 drugs scored in `txgnn/`, Engine K flags cross-disease promiscuous hubs (the 4 drugs — `Nafarelin`, `Histrelin`, `Nilotinib`, `Tretinoin` — appearing in the top-100 of both `ADSS1` distal myopathy and `CDKL5` infantile encephalopathy) and identical-score embedding-collapse blocks (`>= 3` drugs sharing a score within `1e-5`, flagging 2,491 rows on `ADSS1` and 2,496 rows on `CDKL5`, including the nine `11beta-HSD1` compounds collapsed at `2.888651`).

**Reverses if:** N/A — empirical API schemas and invariant-enforced engine boundaries.


---

## D-017 — Layer 3 adversarial verification, OpenFDA single-ingredient label rule, strict tissue withholding (OQ-1), and DrugMechDB paths
**2026-10-18 · Status: active · evidence-backed**

`crates/layer3` (`dr-layer3`) and `crates/sources/src/openfda.rs` implement the five adversarial verification rules in `ARCHITECTURE.md` §5 and assemble complete 4-slot `Candidate` records via `dr_core::CandidateBuilder`:

1. **Rule 1 (`isoform.rs`) — Isoform identity resolution (`D-008`, `D-014`).**
   - Unresolved symbol claims (such as `@CHEMICAL_2_4_thiazolidinedione -> @GENE_ADSS` in `PMID:21073882`, indexed only under pre-rename symbol `"ADSS"` with rat gene tag `NCBIGene:289276` and no isoform-specific antibody/accession proof) are typed `IsoformResolution::Unresolved` and blocked from filling Slot 2 (`CompoundToTarget`).
   - Verified claims are typed `IsoformResolution::Resolved` with an explicit `IsoformMethod`: `DirectCellScreenAccession` (Rarebase Function NGN2 human glutamatergic neuron RNA-seq for `CDKL2 [NCBIGene:8999]`), `AntibodyImmunogenVerified` (Cheng 2022 `PMID:36058289` ABclonal `A6516` -> residues 1–280 of `NP_001117.2` -> `UniProt:P30520` `ADSS2`), `InlinePubTatorGeneAccession`, or `L1000ProbeGeneId`.

2. **Rule 2 (`direction.rs` + `openfda.rs`) — Regulatory label & PubTator direction check.**
   - Live OpenFDA `/drug/label.json` queries `search=openfda.generic_name:"<COMPOUND>"&limit=3` and selects the first record where `is_single_ingredient()` (`openfda.substance_name.len() <= 1`) is true (`parse_best_label`). **Why:** verified on live OpenFDA that `limit=1` on `METFORMIN` returns a combination product (`SITAGLIPTIN AND METFORMIN HYDROCHLORIDE`) first, whereas `limit=3` + `is_single_ingredient()` cleanly selects single-ingredient `METFORMIN HYDROCHLORIDE` (`SPL ID: 19e4bfb8-2ed1-4a6b-adf5-853ad2953362`).
   - `OpenFdaLabel::find_warning_matches` scans `boxed_warning`, `contraindications`, `warnings_and_precautions`, `warnings`, and `adverse_reactions` while **deliberately excluding `indications_and_usage`** so an approved antiepileptic or myopathy therapy is not self-flagged for naming the disease it treats.
   - Compounds missing from US FDA prescribing labels (e.g. `imeglimin`, `pinitol`, `BRD-K79410674`) return HTTP 404 from `api.fda.gov`; `fetch_drug_label` caches `{"results":[]}` on 404 so offline replays never hit the network.
   - Combined with built-in + custom `OnSidesLibrary` (`OnSIDES` v3.1.0 Boxed Warning / Contraindication / Warning records) and live PubTator 3 `@CHEMICAL_* -[CAUSE]-> @DISEASE_*` edges, Rule 2 rejects `Clozapine` (TxGNN #1 on CDKL5, `direction_check_passed = false` on FDA Boxed Warning for dose-related seizures + `94` PubTator `CAUSE` seizure publications) and `Penicillamine` (TxGNN #3 on ADSS1, `direction_check_passed = false` on FDA Warnings for drug-induced myasthenia gravis / polymyositis + `46` PubTator `CAUSE` publications).

3. **Rule 3 (`tissue.rs`) — Strict Slot 3 (`TissueContext`) withholding of cancer-cell-line-only and non-target-tissue hits (`OQ-1`).**
   - A compound fills Slot 3 (`TissueContext`) only when its measurement context matches the case's `target_tissues` (`context_matches_target_tissues`, e.g. NGN2 cortical neurons for `Brain_Cortex` or skeletal muscle in vivo for `Muscle_Skeletal`) **and** it is deliverable to the target tissue (BBB permeability for CNS cases; systemic bioavailability for skeletal muscle).
   - Cancer-cell-line-only SigCom LINCS L1000 hits (`PC3`, `MCF7`, `A549`, `JURKAT`, `THP1`, `NOMO1`, where `tissue_matched == false`) and non-target-tissue literature hits (`imeglimin` and `adenylosuccinate` measured in pancreatic islets `PMID:40638403` for skeletal-muscle `ADSS1` myopathy) are **withheld from 4-slot emission** (`MissingSlots([TissueContext])`) and surfaced in `Layer3Report::withheld_candidates` alongside `proposed_screens`.

4. **Rules 4 & 5 (`counter_evidence.rs` + `lib.rs`) — Counter-evidence search, structural `SourceType` tagging, and `DrugMechPath` output.**
   - Every candidate is audited before ranking for contradicting PubTator directional edges and curated mechanistic counter-evidence, including **Sekine et al. 2023 (*J Biol Chem*, `PMID:36642191`)** showing standalone `Oxypurinol` is measurably less effective than `Allopurinol` at inhibiting XDH because spontaneous re-oxidation of the `Mo(IV)` cofactor weakens oxypurinol binding without allopurinol's electron transfer (`contrasts_with: "ExpertCorrespondence (clinical letter recommending standalone oxypurinol)"`).
   - Every evidence record is tagged with a structural `SourceType` (`PeerReviewed`, `Preprint`, `RegulatoryLabel`, `CuratedDatabase`, `ComputationalPrediction`, `ExpertCorrespondence`), and every emitted 4-slot candidate carries a 5-node, 4-edge `DrugMechPath` (`Drug -> TargetGene -> DiseaseGene -> BiologicalProcess -> DiseasePhenotype`).

**Reverses if:** if Tahoe-100M / wet-lab validation (`OQ-1`) shows specific cancer cell lines predict neuronal/muscle direction with calibrated precision, `tissue.rs` can admit those lines at a tagged lower confidence tier rather than withholding Slot 3.


---

## D-018 — Benchmark harness: MATRIX supplies both positives and negatives; ORDON cannot
**2026-10-22 · Status: active · evidence-backed**

`crates/bench` (`dr-bench`) implements the §7 harness. Four empirical findings forced its shape, all verified against the real files on 2026-10-22.

**1. ORDON is a disease×disease network, not drug×disease negatives.** `ARCHITECTURE.md` §7 and `D-004` name ORDON as the negative set. The counts in those documents are right — 793 diseases, 5,000 maximally-distant pairs from ORDO — but the shape is not. Downloaded from Zenodo record `20694608` (`ORDON_df.csv`, md5 `e3370694421bb5dd2c2dea218bc662c7`, 5,000 rows), the columns are:

```
d1_disease_id,d1_disease_label,d2_disease_id,d2_disease_label,unique_key
```

There is **no drug axis at all**, and the ids are `ORPHA_` codes. It is built for a disease-association proxy task and cannot label a drug×disease pair. There is deliberately no ORDON variant in `LabelBasis`.

**2. Negatives come from MATRIX's own `is_known_negative`.** `everycure/matrix-scores` carries 38,408 `is_known_negative` rows alongside 25,046 `is_known_positive`, in the same identifier space as the positives — no crosswalk needed. This is strictly better than ORDON for our purpose and was already in the download `D-003` committed to.

**3. `rank_drug`, never `rank_disease`.** The scores table carries both and the names invite the wrong choice. Measured on `MONDO:0100039` (1,748 scored drugs): `rank_drug` runs 1..1,748 and is the rank of each drug for that disease; `rank_disease` runs 1,363..18,925 and is the rank of that *disease* for the drug, across 24,371 diseases. Reading `rank_disease` as a repurposing rank yields four-figure numbers that make every baseline look buried and every result look differentiating. Also: `scores.source` is a CHEBI CURIE while `drug-list.id` is an Every Cure `EC:` id — the join key is `scores.source_ec_id`.

**4. The labeled set does not cover the anchor cases.** Across `MONDO:0014877` (ADSS1 myopathy), `MONDO:0100039` (CDKL5 disorder) and `MONDO:0010396` (DEE 2) there is exactly **one** curated indication in `everycure/indications-list` — Ganaxolone × CDKL5 disorder, on-label — and **zero** `is_known_negative` rows. Specificity cannot be measured on the anchors at all. That is a property of the labeled set, not of the pipeline, and `bench/labeled_set.yaml` states it rather than padding around it.

**Measured baseline ranks for the anchors** (MATRIX `rank_drug` of 1,748; TxGNN of 7,957):

| disease | drug | MATRIX | TxGNN |
|---|---|---|---|
| CDKL5 disorder | Allopurinol | **56** | **7,077** |
| CDKL5 disorder | Clozapine | 31 | 1 |
| CDKL5 disorder | Ganaxolone (on-label) | 650 | 3,515 |
| ADSS1 myopathy | Metformin | **857** | **7,408** |

**MATRIX is a far stronger baseline than TxGNN on the CDKL5 anchor** — #56 of 1,748 is inside the top 3.2%, so allopurinol/CDKL5 is *not* a differentiating pair against MATRIX at any sensible cutoff, though it is against TxGNN. This is why `DifferentiatingPair` requires **every covering arm** to bury a pair rather than any one of them: picking the least favourable arm would manufacture the project's headline result. Note also that MATRIX ranks clozapine #31 for an epilepsy disorder — a drug Layer 3 rejects on an FDA Boxed Warning for dose-related seizures — and ranks its own curated on-label pair #650.

**Design rules the crate encodes:**
- **A pair that was never run is not a miss.** `PairOutcome::NotRun` is excluded from every scored denominator and reported as its own count, alongside a `coverage()` figure.
- **An empty denominator is `None`, never `0.0`.** Every rate returns `Option<f64>` and renders as `n/a`. "Nothing measured" and "measured zero" must not look alike.
- **The pilot effect size has no numeric accessor.** `labels::UntunableEffect` holds the n=9 cohort's −63.2% as prose with `reported()` / `design()` / `evaluable_n()` and no `value() -> f64`. A ranker cannot be tuned against a number it cannot obtain. Adding such an accessor would reverse the clinical-anchor rule in `CLAUDE.md`.
- **The project's own hypotheses are not labels.** Metformin is absent from BM-001's labels on purpose; the supporting evidence (Cheng 2022, `PMID:36058289`) is a mechanistic measurement, not an indication, and labeling it would make the benchmark score the pipeline against its own premise. Asserted by a test.
- **A declared-unscorable entry is allowed; a silently empty one is not.** `BenchmarkEntry::unscorable_reason` must be set for an entry with no labels, so ADSS1 still contributes abstention and emission behaviour without inventing labels.
- **An uncovered baseline is absent, not last.** `MatrixArm::lookup` returns `None` for a pair the extract does not contain, and `BenchmarkReport::baseline_arms` lists which arms loaded.
- **Pipeline failure is not a coverage gap.** `EntryStatus::Failed` is counted separately from `NotAttempted`.

**Python boundary.** `bench/extract/matrix_extract.py` converts the 11 Parquet shards (~3.6 GB, 39,508,102 rows) into a tidy CSV of just the benchmark's pairs. This is one-off data prep under the `tahoe_check/` precedent, not pipeline code: Rust reads only the CSV. Recorded here because `CLAUDE.md` requires a decision record for any Python touching the main pipeline — if extraction becomes recurring rather than a refresh, the fix is the `parquet` crate in `dr-sources`, not more Python. Bulk downloads live in `data/benchmark/` and are gitignored.

**First live run, 2026-10-22** (`dr bench run --live`, both anchors, `coverage 100.0%`, `0` failures): `Allopurinol` emitted **#1** on CDKL5; `Ganaxolone` **not surfaced**; recall@10 `50.0%`, MRR `0.500`; abstention `0.0%` of 2; `Metformin` emitted on ADSS1 as an unlabeled emission; **`0` differentiating pairs.**

Two consequences worth stating next to the design:

1. **The project's central claim is not yet demonstrated against the best baseline.** The differentiating-pair count is zero because MATRIX ranks allopurinol #56/1,748 for CDKL5 — inside the top-100 cutoff. Against TxGNN alone it would have counted. Demonstrating the claim needs labeled entries where MATRIX genuinely fails, which is a reason to prioritise `OQ-4` over further pipeline work.
2. **Confirmatory recall on the anchors is 0/1, and that is structural.** Ganaxolone is a symptomatic GABA-A modulator with no paralog-compensation mechanism; Layer 1 picks a paralog target before Layer 2 looks for a compound, so the route cannot reach it. This is the division of labour `D-007` already describes. The harness measures a deliberately narrow route, and a 50% recall over two positives is not a system-level score.

**Amended by `D-019` (2026-10-22).** The claim above that negatives come from MATRIX's 38,408 `is_known_negative` rows is correct that the rows exist and wrong about what they contain: every one of them is in `matrix-scores`' *unscored* residue, with no `rank_drug`, no `source_ec_id` and therefore no drug name and no MATRIX rank. They are usable as negatives only after resolving `scores.source` through `drug-list.translator_id`, and they can never carry a baseline rank. See `D-019`.

**Reverses if:** a rare-disease drug×disease negative set with real identifiers and curated non-indications appears (the SIMPATHIC set at `github.com/fotais/simpathic-computational-drug-repurposing` is drug×disease and retrievable, but its 6,491 negatives are unlabeled-by-absence and keyed on UMLS CUIs, so it needs a crosswalk and a weaker negative basis). Growing the set past the two anchors needs a disease→causal-gene join plus a curated variant per disease; see the open item below.



---

## D-019 — OQ-4 resolved: ClinVar supplies the variant, so the benchmark scales without hand-curation and without dropping Layer 1a

**Decided 2026-10-22.**

`OQ-4` framed scaling the labeled set as a two-way choice: hand-curate ~20 variants, or score a disease-level arm that skips Layer 1a and measures less. **Neither was necessary.** Layer 1a needs a *molecular consequence*, and ClinVar publishes pathogenic variants with a review status and an HGVS name from which the consequence class is readable. Each entry therefore gets a real, cited, dated variant, with the variant gate intact.

**The join, source by source** (`bench/extract/benchmark_entries.py`):

| what | source | key |
|---|---|---|
| disease | `everycure/disease-list` | MONDO id, `Orphanet:` xref, speciality flags |
| causal gene | Orphanet `en_product6` | Orphanet code → gene + HGNC / Ensembl / SwissProt |
| variant | ClinVar `variant_summary.txt.gz` | gene symbol → pathogenic variant + HGVS + review status |
| zygosity | Orphanet `en_product9_ages` | inheritance mode → zygosity, sex |
| tissue | Orphanet `en_product4` | HPO terms → brain / skeletal muscle |
| labels | `everycure/matrix-scores` | on-label, off-label, known-negative |

**Two labeled sets, kept separate.** `bench/labeled_set.yaml` keeps the two hand-verified anchors; `bench/labeled_set_matrix.yaml` holds the 32 generated entries. They are not merged, because they carry different evidence and measure different things — merging would average a deep hand-verified mechanistic route into a broad shallow one and report a single misleading recall figure. A test asserts they stay disjoint.

**Result:** 32 entries (§7 asks for 20–50), 16 runnable, 16 declined with a stated reason, 26 positives, 66 negatives across 34 diseases. **This is the first time specificity is measurable at all** — the anchors had zero curated negatives across all three anchor MONDO terms.

### The correction that matters: `matrix-scores` holds two row populations

`matrix-scores` has 39,508,102 rows, and they are not homogeneous:

- **39,444,648 scored rows** — `rank_drug` and `source_ec_id` present, carrying `ec_indications_list_on_label` (1,132) and `_off_label` (493) across 651 diseases.
- **63,454 label-only rows** — *neither* `rank_drug` nor `source_ec_id`, carrying **all** 25,046 `is_known_positive` and **all** 38,408 `is_known_negative` flags.

Not one known-positive or known-negative row is scored. The two label families are mutually exclusive: when one is set the other is NULL. `D-018` proposed those 38,408 negatives as ORDON's replacement without noticing they have no drug name and no rank. They are still usable — `scores.source` is a CHEBI CURIE that resolves through `drug-list.translator_id` (27,175 of 38,408, 71%, across 1,435 diseases) — but **a negative can never carry a MATRIX baseline rank**, because MATRIX never scored it. That is a property of the label, and it means these negatives test *our* specificity and say nothing about MATRIX's.

Counting labels without splitting these populations overstates the usable set by an order of magnitude: the first pass of this work reported 97 candidate diseases averaging ~20 labels each; the true figure is 32 candidates whose positives come from a different column family entirely. This is the third identifier trap in this dataset after `rank_drug` vs `rank_disease` and `source` vs `source_ec_id`, and like both of those it fails silently in the direction of looking better.

### What the generator refuses to do

An entry is declined, with its reason recorded in `CaseAvailability::Unavailable`, rather than guessed at:

- **A variant not linked to this disease (4).** ClinVar pools a gene's pathogenic variants across every disorder it causes. `PhenotypeIDS` must name the entry's MONDO id or Orphanet code. **This caught a real error:** RYR1 malignant hyperthermia (`MONDO:0018493`) is a gain-of-function channelopathy whose ClinVar variants are all missense, but the gene's best-reviewed derivable variant is a frameshift annotated to *central core myopathy* — a different RYR1 disease. Without the gate the entry would have run the pipeline against a variant causing the wrong disorder. The gate is the submitters' own annotation, so it establishes that somebody deposited this variant *for this disease*; it does not establish that the variant is typical of it.
- **Gain-of-function genes (3).** Orphanet annotates the mechanism directly. Paralog upregulation is contraindicated for a gain-of-function lesion, so a representative loss-of-function variant would misstate the mechanism. Checked before the tissue rule, because mechanism is the decisive fact.
- **No derivable variant among the disease-linked ones (4).** Missense and in-frame indels are excluded: `MolecularConsequence` distinguishes hypomorphic missense, dominant-negative and gain-of-function, and that is not readable from an HGVS string. ClinVar review status below 2 stars is also excluded.
- **No brain or skeletal-muscle tissue (5).** `dr_layer3::tissue::context_matches_target_tissues` returns **`true`** when `target_tissues` is empty, so a case with no tissue would make Slot 3 trivially satisfiable and inflate every emission count in the set. Tissue is required, never defaulted. A test asserts no runnable generated case has an empty `target_tissues`.

**Generated cases are representative, not real patients:** a real, cited ClinVar pathogenic variant in the real Orphanet causal gene, assembled into the normalized form Layer 1a consumes. Every generated case file carries that statement in its header and a test asserts it is there.

**Known limitation, stated rather than hidden.** Nonsense and frameshift variants are emitted as `nonsense_or_frameshift_with_nmd`. Whether a given PTC actually triggers NMD depends on its position relative to the final exon-exon junction, which `variant_summary.txt` does not carry. This affects `endogenous_adaptation_plausible` only — `paralog_upregulation_permitted` is driven by loss of function, which the Orphanet association type and the variant class together establish. Each affected entry records the assumption in `notes`.

### Two defects the first live run exposed, both fixed

- **The baseline denominator counted rows that were never ranked.** `matrix_extract.py` computed each disease's `drugs_scored` over *all* its `matrix-scores` rows, so the unscored residue described above was included in the denominator of a rank drawn only from the scored rows. DMD reported `#680/1748` where 1,742 drugs were actually scored. Ranks were never wrong; `BaselineRank::percentile` was, slightly, and in the flattering direction. This is the same two-populations error as the one `D-019` was written to correct, surviving in a second script — a sign that the split belongs in one shared place if a third consumer ever appears.
- **The generator was not deterministic.** Positives were emitted in DuckDB's row order, which is not stable across runs, so regenerating produced a gratuitously different file (Viltolarsen and Givinostat swapping places in DMD) and made a real diff impossible to see. Positives are now ordered by baseline rank, then name; negatives already sorted by name. Two consecutive runs now produce byte-identical output, which is what makes `bench/labeled_set_matrix.yaml` reviewable as a committed artifact rather than a snapshot of one afternoon.

**Python boundary.** `bench/extract/benchmark_entries.py` is one-off data prep under the same `tahoe_check/` precedent as `matrix_extract.py`: it reads 3.6 GB of Parquet, 70 MB of Orphanet XML and a 456 MB ClinVar dump, and writes YAML that Rust then owns. No Python enters the pipeline. Inputs live in `data/benchmark/` and are gitignored.

**Reverses if:** a curated variant-level rare-disease benchmark with molecular consequences appears, in which case the ClinVar derivation step is replaced by a direct read. The two-set split reverses only if the anchors ever acquire enough curated labels to be scored the same way as the generated set — which would need curated indications for MONDO:0014877 and MONDO:0100039 that do not exist today.

---

## D-020 — An unevaluated direction check fails closed; Slot 4 is unfilled, not passed

**Decided 2026-10-22.** Found while verifying `D-019`'s live run, not by a test.

`dr layer3 direction Sevoflurane --disease "Malignant hyperthermia of anesthesia" --target RYR1` reported **`Direction check passed: true | Risk tier: Low`**. Sevoflurane is a canonical triggering agent for malignant hyperthermia. The supporting evidence gave the game away: *"contains no boxed warning, contraindication, or warning for `[]`"*.

**Cause.** `derive_phenotype_hazard_keywords` recognises two phenotype families — seizure/encephalopathy and myopathy — matched on disease name, gene symbol, target tissue or specific HPO terms. They were written for the two anchors. A disease outside both yields an empty keyword list, and every scan in `evaluate_safety_direction` searches *for* those keywords: the OpenFDA label scan, the OnSIDES scan and the PubTator cause-relation scan all return empty, and empty was being read as "nothing found" rather than "nothing asked".

**This is invariant 1 inverted.** The four-slot contract says an empty slot *blocks emission* and does not lower a score. Slot 4 was doing the opposite — an untested slot was satisfying itself. The failure direction is the one that matters: a contraindicated drug acquires a clean safety record.

**Decided:** an empty hazard list sets `direction_check_passed = false` with an explicit `NOT EVALUATED` flag, and suppresses the two "nothing found" evidence records, because reassurance drawn from an empty query is a statement about the query and reads as clearance. The CLI additionally warns which disease families it can derive keywords for.

**Blast radius, measured not assumed.** No current result changes. Every runnable generated case carries brain or skeletal-muscle tissue by construction, so keywords always derive; a test (`every_runnable_case_derives_at_least_one_hazard_keyword`) now asserts that for the whole set, so an entry that would silently stop measuring safety cannot enter it. The anchor live run is unchanged: allopurinol still emitted #1 for CDKL5, metformin still emitted for ADSS1. One unit test had to change — it passed `&[]` for the ADSS1 safety map as a shortcut, which was asserting the defect; it now derives the real keywords from the case and checks `myopathy` is among them.

**What this does not fix.** Hazard-keyword coverage is still two families. For the 16 runnable generated entries that is adequate only because they are all brain or muscle diseases; the list does not cover cardiac, hepatic, renal, haematologic or ophthalmic hazards, and the ad-hoc `direction` subcommand now abstains rather than answering for anything outside them. Widening it is a Phase 2 item: the honest version derives hazards from the case's own HPO terms rather than a hand-written table, which also removes the hardcoded anchor names from a code path that is supposed to generalise.

**Reverses if:** nothing foreseeable. Failing closed on an unevaluated safety check is not a tunable.

---

## D-021 — Closing out Phase 1's §8 gaps: snapshot tests land, the PaperQA2 sidecar is moot, the evidence store is not

**Decided 2026-10-22.** `ARCHITECTURE.md` §8 and §9 list three Phase 1 items that were never built. Taking them one at a time rather than leaving them as a vague "Phase 1 is done".

**1. `insta` snapshot tests — built.** §8's testing row asks the question "did this refactor change what we emit for CDKL5?", and until now nothing could answer it. Three files, all offline and deterministic:

- `crates/layer1/tests/snapshot_variant_gate.rs` — all 72 combinations of consequence × zygosity × (autosomal, X-linked female, X-linked male). The gate decides `paralog_upregulation_permitted`, which decides whether Layer 2 runs at all. Three invariants are additionally asserted rather than merely snapshotted, because a snapshot needs a human to read it and these must fail loudly: gain-of-function and dominant-negative lesions never permit paralog upregulation, endogenous adaptation is never claimed without a PTC, and X-linked mosaicism is claimed only for a heterozygous female on the X.
- `crates/layer1/tests/snapshot_paralog_scoring.rs` — the seven-dimension scorer, deliberately including the 5/7 shape it produces **today** with Foldseek and CRISPR absent. This is the before-picture for Phase 2.
- `crates/layer3/tests/snapshot_safety_direction.rs` — Slot 4, including the `D-020` case. That defect was not in a verdict but in what the verdict was *built from*, which is the kind of thing a snapshot catches and a boolean assertion does not.

Fixtures carry fixed dates, never `Utc::now()`, so the snapshots do not churn and reviewers do not learn to accept diffs unread. Fixture values are chosen to avoid degenerate results (a single-tissue expression fixture yields cosine 1.00 by construction and tests nothing); each file states which of its numbers are real and which are invented, so a snapshot is never mistaken for a measurement.

**2. The PaperQA2 sidecar is moot, and the conditional that made it so has now been recorded.** §8 recommended "sidecar first, reimplement in Phase 2 if Engine L survives the week-one test." Engine L survived that test on 2026-10-18 (`D-014`) **without the sidecar ever being built** — PubTator 3's relation endpoints plus `GeneRef::query_symbols()` expansion recovered Cheng 2022, Inoue 2025, Silvestre 2024 and Bereshneh 2025 directly. The conditional therefore resolved in a way the document does not reflect: there is no Python in the critical path and no reason to add one. `sidecar/paperqa/` is removed from the planned layout. If in-text citation binding to specific passages is wanted later, that is a Rust retrieval loop against the same APIs, which §8 already costs at a few hundred lines — and it is the part this project should own anyway.

**3. The evidence store is not built, and is not being quietly dropped.** §8 specifies `sqlx` + SQLite; there is no `sqlx` dependency anywhere. What exists instead is the content-addressed file cache keyed on `(source, query, date)`, which satisfies invariant 4 — every external query is reproducible with its original query date — but holds *raw responses*, not *derived evidence records*. Nothing today can answer "show me every candidate we have ever emitted that rested on `PMID:38326557`", which is the question a store exists for. Deferred rather than done, and tracked as `OQ-7` so it stops being invisible.

**Reverses if:** snapshot churn becomes a review burden, in which case the fix is narrower fixtures, not deleting the snapshots. The PaperQA2 decision reverses only if Engine L's precision turns out to need passage-level binding that PubTator cannot supply.

---

## D-022 — Paralog scoring dimension 7 is computable; the anchors are not in any screen we can obtain

**Decided 2026-10-22.** Phase 2's first dimension. Also corrects `ARCHITECTURE.md` §3.1b.

**Built.** `dr_sources::paralog_redundancy` loads Dede et al. 2020 Additional file 3 (Table S2), the enCas12a combinatorial-knockout screen: **403 paralog pairs × 3 cancer cell lines** (A549, HT29, OVCAR8), reported as zdLFC. Wired into Layer 1 via `run_live_with_redundancy` and `dr --redundancy <path>`. Citation travels with the claim as `Provenance::Primary(PMID:33059726)` — a file path is not a citation.

| | |
|---|---|
| Source | Dede M, McLaughlin M, Kim E, Hart T. *Genome Biology* 21:262 (2020) |
| PMID / DOI | `33059726` / `10.1186/s13059-020-02173-2` |
| File | `13059_2020_2173_MOESM3_ESM.txt`, from `static-content.springer.com` (PMC serves an interstitial, not the file) |
| Shape | TSV; first column `GENEA_GENEB`, one column per cell line |
| SL threshold | zdLFC < −3, the authors' own; 24 of 403 pairs qualify, which reproduces their reported count |

**The lookup has three outcomes, not two.** `RedundancyEvidence` is an enum rather than an `Option` because "no screen was consulted" and "a screen was consulted and does not contain this pair" are different claims that happen to produce the same `Unscored` dimension. The first version collapsed them, and the report said *"dataset not loaded"* while a 403-pair dataset sat loaded in memory — which would tell a reader the fix is to supply data when the real answer is that nobody has run the experiment. It now reads *"not screened: Dede 2020 enCas12a double-knockout screen covers 403 paralog pair(s) and this is not one of them"*, which is attributable and quantified.

**Screened-and-negative scores low; unscreened scores nothing.** `D-016`'s rule, applied: ABL1/ABL2 was measured and showed no buffering, so it scores 0.05 — a measurement. A pair absent from the library is `Unscored`. Collapsing these would let a gap in a 403-pair library masquerade as a finding about the biology.

**Scoring is coarse and monotone on purpose.** Four bands keyed to the authors' own threshold. zdLFC is a z-score against each screen's own control distribution, so treating −6 as "twice as buffered" as −3 would be inventing precision the assay does not carry. The strongest context drives the score rather than the mean, because buffering in one cell line and not another is still buffering, and averaging would let two null contexts erase a real hit.

**Symbol aliasing is mandatory here.** Screens publish symbols; invariant 3 says genes are accessions. The lookup projects the accession back onto every symbol the gene has held (`lookup_with_aliases`). `D-014` recorded the same trap in PubTator: HGNC renamed `ADSS`→`ADSS2` and `ADSSL1`→`ADSS1`, and a pre-rename dataset is indexed under the old spelling. A current-symbol-only lookup returns nothing, **and the miss is indistinguishable from "this pair was never screened"** — an absence of evidence manufactured by a naming change. Pair keys are also order-insensitive, for the same reason.

### The finding: this does not meet Phase 2's success criterion, and cannot

§9 asks that *on CDKL5 input, CDKL2 ranks top paralog on computed evidence rather than cited evidence*. **Neither anchor pair is in the screen** — not CDKL5/CDKL2, not ADSS1/ADSS2 — so dimension 7 stays `Unscored` for both, and CDKL2's #1 rank still rests on `substrate_overlap` 0.90 and `published_compensation` 0.85, both from `PMID:38326557`, a paper that already states CDKL2 compensates for CDKL5. The circularity Phase 2 exists to break is still there.

This is not a defect in the loader. Dede et al. selected candidate pairs for essentiality in cancer cell lines, which is a different selection criterion from "causes a rare monogenic disease". **The published experimental screens do not cover the pairs this project cares about**, and that is a fact about the field, not about our code.

### Correction to `ARCHITECTURE.md` §3.1b

§3.1b describes "the AbbVie enAsCas12a double-knockout screen covering all 36,648 human paralog pairs". Two things are wrong with that as written:

- The enCas12a screen actually obtainable (Dede 2020) covers **403** pairs, not 36,648.
- The 36,648 figure belongs to a later and different study — a 2024 bioRxiv preprint / 2025 *Cell Reports* paper on genome-scale paralog mapping. **Not verified:** its data-availability statement could not be retrieved (publisher returned HTTP 403, bioRxiv HTTP 429), so whether that dataset is downloadable, and whether it covers CDKL5/CDKL2, is unknown. No URL is recorded here because none was confirmed, and a plausible-looking one is worse than none.

§3.1b updated to state the real coverage and to mark the genome-scale dataset as sought but unverified.

**Reverses if:** a genome-scale paralog screen covering CDKL5/CDKL2 becomes obtainable — in which case it loads through the same `ParalogRedundancyLibrary::merge` path and this entry's conclusion flips.

> **Reversed the same day by `D-023`.** The screen was obtained through a browser. Both anchor pairs are in it, and **this entry's correction to `ARCHITECTURE.md` was itself wrong**: the AbbVie attribution and the 36,648 figure were both right, and the only true statement here is that Dede 2020 is a different, smaller screen. See `D-023`.

---

## D-023 — The AbbVie 36K paralog screen, obtained; CDKL5/CDKL2 is screened but the assay could not see it

**Decided 2026-10-22,** hours after `D-022`, which this reverses in part.

`D-022` concluded that no obtainable screen covered the anchors, and "corrected" `ARCHITECTURE.md` §3.1b for mis-attributing a 36,648-pair screen to AbbVie. **That correction was wrong.** The paper is Flister, Verduzco, Petiwala, Ghekas, Shi, Lu and Dezso, *"Mapping Genetic Interactions of All Paralogs in the Human Genome"*, bioRxiv `10.1101/2024.07.16.603642` — AbbVie authors, and Supplemental Table S1 is literally named `36K_paralog_enCas12_library`. §3.1b was right on every point. What `D-022` actually established is narrower: Dede 2020 is a different, smaller screen, and automated retrieval had failed. The lesson is that "I could not fetch it" is not evidence about what exists, and I wrote it up as though it were.

Retrieved by driving a browser to the supplementary-material page, which served the link that `curl` could not reach: a 59 MB zip of eight tables.

**Extracted** by `bench/extract/paralog_redundancy_flister2024.py` into a TSV Layer 1 reads: **35,108 pairs**, 34,545 with expression for both genes. `ParalogRedundancyLibrary::load_flister_2024_gi`, selected by file extension. Both anchor pairs are present.

### The expression gate, which is the real result

Table S2 carries one cell line (NCI-H1299) *with* the expression of both genes; Table S5 carries ~20 lines *without*. S2 was the right choice, and the anchors show why:

| pair | diff_z | expression | reading |
|---|---|---|---|
| ADSS1 / ADSS2 | **−1.134** | 4.25, 5.13 — both on | a real measurement: weak buffering |
| CDKL2 / CDKL5 | −0.711 | 0.68, **0.33** — neither on | **no information** |
| CDKL1 / CDKL5 | −1.531 | 2.15, **0.33** | **no information**, despite looking like buffering |

A double knockout of two genes that are not transcribed cannot reveal that one covers for the other. The near-zero score for CDKL2/CDKL5 is exactly what an unexpressed pair produces in a fitness screen. **Scoring it as "measured, no buffering" would have retired this project's central hypothesis on the strength of an experiment incapable of testing it** — and `D-022`'s scoring bands would have done precisely that, landing CDKL1/CDKL5 at 0.60 "sub-threshold buffering" from a gene sitting at 0.33.

So `RedundancyEvidence` gains a fourth state, `NotInformative`, and `ContextScore::is_informative` gates on `EXPRESSION_FLOOR = 1.0` (log2 scale, ≈1 TPM). The floor is a judgement call; the evidence it is in the right neighbourhood is that any value between about 1 and 3 separates the two anchors identically. A dataset reporting no expression at all (Dede 2020) is taken at face value, because a gate can only apply where the data exists to apply it.

This is `D-017`'s tissue-relevance problem reappearing one layer down, and in its more dangerous direction. `D-017` withholds cancer-line L1000 data from Slot 2 because it might assert something false about neurons. Here the same cancer-line bias threatened to assert a **negative** about neurons — and a negative is harder to notice, because it looks like diligence.

### Where this leaves Phase 2's success criterion

| anchor | dimension 7 | effect |
|---|---|---|
| ADSS1 → ADSS2 | **scored 0.35**, measured double knockout, diff_z −1.134 | 5/7 dimensions, composite 0.778 |
| CDKL5 → CDKL2 | `Unscored`, assay uninformative | unchanged at 5/7, composite 0.615 |

Half met. ADSS1's paralog now carries experimental redundancy evidence rather than only cited evidence. **CDKL5's does not, and no existing screen can supply it**, because the published screens are fitness assays in cancer lines and CDKL5 is a neuronal gene that those lines do not express. That is not a gap in coverage to be closed by finding another file; it is the wrong assay for the question. The honest next step is the one the architecture already has a mechanism for — `proposed_screens` — now with a concrete and well-specified ask (`OQ-9`).

**Reverses if:** a paralog double-knockout screen is run in a neuronal model. Nothing else changes the CDKL5 answer.

---

## D-024 — `OQ-1` resolved: Tahoe can serve as a prior; and a null from a fitness screen must never count against a neuronal target

**Decided 2026-10-22.** Resolves `OQ-1`, open since before any code existed. Corrects the reasoning (not the conclusion) of `D-023`.

**`OQ-1` asked** whether Tahoe-100M, being entirely cancer lines, is usable as a Layer 2 prior for neuronally-biased targets, with the pre-check *"is CDKL2 expressed in those lines at all?"* `tahoe_check/tahoe_probe.py` had been written for this and never run.

**Answer: yes, they are expressed — my prediction was wrong.** In A549 (2 shards, 90 drugs, DESeq2 `baseMean`):

| gene | median baseMean | expressed rows |
|---|---|---|
| CDKL5 | **427.3** | 128/128 |
| ADSS2 | 101.3 | 128/128 |
| CDKL2 | **19.7** | 122/128 |
| ADSS1 | 9.9 | 117/127 |

I had predicted non-expression from the single data point `D-023` rests on — CDKL5 at 0.33 and CDKL2 at 0.68 in NCI-H1299. That is one cell line, on a different normalisation, and it does not generalise. **Tahoe is usable as a shortlisting prior for these targets**; cancer-line compound data is not structurally blind to them, and `ARCHITECTURE.md` §10's worry that screens become "a standing budget line" is not forced by expression.

### The real limit is the readout, not expression

With the probe's answer in hand, Flister Table S5 becomes readable — 20 cell lines, and A549 is among them:

```
CDKL2_CDKL5   every one of 20 contexts >= -0.24;  A549 = +0.92
CDKL1_CDKL5   strongest -0.62
CDKL3_CDKL5   strongest -0.91
```

So in a line that demonstrably expresses both genes, CDKL5 and CDKL2 show **no buffering at all** — the A549 value is positive, the opposite direction. Taken at face value that is evidence against this project's central hypothesis.

It should not be taken at face value. **These screens read out proliferation.** A549 is a lung adenocarcinoma line whose growth does not depend on CDKL5 phosphorylating neuronal substrates, so its fitness is silent on whether CDKL2 can cover that function where it matters. The null is uninformative for a reason that has nothing to do with expression.

**`D-023`'s conclusion stands and its reasoning does not.** It argued the CDKL5 answer needs a neuronal assay *because the genes are not expressed in screened lines*. They are. The correct argument is that the **readout** is wrong, which is a stronger claim: no amount of additional cancer-line screening fixes it, and expression data cannot detect the problem.

**Decided:** a null from a fitness-readout screen may **raise** dimension 7 but must never **lower** it for a target whose relevant function is not cell fitness. `RedundancyReading::NullResult` carries the null up to Layer 1, which holds `case.target_tissues` and decides: proliferative context → scored 0.05; brain, muscle, nerve or unknown → `NotInformative`, with the readout stated. Unknown tissue is treated as not-relevant, so an unrecognised context suppresses a negative rather than asserting one.

This is exactly the asymmetry `D-017` applies to cancer-line L1000 at Slot 3, now at Layer 1 and pointing at a false negative rather than a false positive. A positive hit from the same screen still counts in full — the dataset is not dismissed, only its nulls, and only for targets it cannot speak to.

**Operational findings worth keeping.**
- Tahoe's layout moved: the DE tables and metadata parquets are under `metadata/`, and the probe's original paths return HTTP 404.
- **Do not scan Tahoe's parquet over HTTP.** DuckDB `httpfs` issues thousands of range requests and HuggingFace rate-limits anonymous IPs at 3,000 per 300s. One 3-shard probe exhausts it, and the failure surfaces as a DuckDB `SerializationException`, not a network error. Download whole shards (one request each) and query locally — `tahoe_probe.py --local` now does this.

**Reverses if:** a paralog screen with a non-fitness readout appears, or someone demonstrates that cancer-cell fitness does depend on the function in question for a given pair. Neither is true today.

---

## D-025 — Dimension 2 built: AlphaFold + Foldseek wired, and every way of having no number is its own state

**Decided 2026-10-23.** `ARCHITECTURE.md` §3.1b's remaining computable dimension.

**Built.** `dr_sources::alphafold` (structure retrieval) and `dr_sources::foldseek` (TM-align shell-out, output parsing), wired through `dr_layer1::run_live_full` and `dr --structures <dir>`. Foldseek stays an external binary, per `CLAUDE.md`'s stack rules.

**Four states, not an `Option`** — `StructuralEvidence`, matching what `D-023`/`D-024` established for dimension 7:

| state | means | dimension 2 |
|---|---|---|
| `NotRun` | Foldseek absent, or `--structures` not given | `Unscored` |
| `NoStructure { reason }` | no AlphaFold model for one of the pair | `Unscored` |
| `NoAlignment` | both models exist; no comparable fold | **`Scored` at 0.0** |
| `Measured { tm_score }` | a TM-score | `Scored` |

`NoAlignment` is the one worth arguing about, and it is scored deliberately: both structures were compared and the answer is that they do not share a fold. That is a measurement. Only the first two are gaps. This is `D-016`'s rule again, and the reason §3.1b calls out v0.1 — *"human BLASTP was never executed, Foldseek was never run, and GTEx was substituted with HPA categorical labels"* — is that all three reported as scored anyway.

**Structural similarity is specifically worth having for the CDKL5 anchor.** Dimension 1 is Ensembl Compara sequence identity, and for CDKL5→CDKL2 it is low and directional: 20.3% one way, 34.2% the other, which is what a short kinase domain aligning into a longer protein looks like. Whether two proteins fold the same way is the better question for whether one can take over the other's substrates, and it is **computed evidence** — which is what Phase 2's success criterion asks for, and what `D-023` showed dimension 7 cannot supply for this pair.

### Two retrieval traps, both of which return HTML where mmCIF is expected

- **A pinned model version rots into a 403.** The first version of `alphafold.rs` built `.../AF-{acc}-F1-model_v4.cif` directly. Every such URL now returns **HTTP 403**: AlphaFold DB is on **v6**. Resolved through `/api/prediction/{accession}` instead, which reports the current `cifUrl` and `latestVersion`, both recorded in provenance.
- **The file host rejects curl-shaped User-Agents.** No UA, or `curl/8.0 ...`, gets 403; `dr-sources/0.1.0` gets 200. The Rust client was always fine — but every shell reproduction of this fetch fails misleadingly without `-A`, which is worth knowing before someone concludes the service is down.

`alphafold::looks_like_mmcif` guards both. Without it a 403 page reaches Foldseek and surfaces as an opaque parse failure three steps away from the cause.

**An accession error caught in passing.** A test fixture used `P51608` labelled "CDKL5". `P51608` is **MECP2**. CDKL5 is `O76039`. Verified all four against `rest.uniprot.org` and recorded them in the test. It was only a comment, but invariant 3 exists because this exact substitution is easy and silent — and a benchmark case in this repo legitimately uses `P51608` for MECP2, which is what made it plausible.

**Not done: Foldseek is not installed here.** The integration is complete and its parser is tested against recorded output, but no TM-score has been computed, so **dimension 2 is still `Unscored` for both anchors** and Phase 2's success criterion is unchanged. Installing a third-party executable is not something to do unasked; `dr --structures` warns and the dimension abstains. Everything up to the binary is verified live.

**Reverses if:** AlphaFold's API shape changes, in which case `parse_prediction` fails loudly rather than constructing a URL that 404s.

---

## D-026 — Dimension 2 computed for both anchors: it supports ADSS2 strongly and does **not** support CDKL2

**Decided 2026-10-23.** Foldseek installed; `D-025`'s integration run for real. First computed structural evidence for either anchor.

### The numbers

**ADSS1 → ADSS2: TM-score 0.990.** Near-identical fold. Combined with dimension 7's measured buffering (−1.134, `D-023`), the ADSS anchor is now supported by **computed evidence on both new dimensions**. 6/7 scored, composite 0.802.

**CDKL5 → CDKL2: TM-score 0.632 — the lowest of the family.** Every structurally closer paralog is a different gene:

| paralog | TM-score | composite rank |
|---|---|---|
| CDK5 | **0.912** | #3 |
| CDK4 | 0.901 | #6 |
| CDK3 | 0.884 | #9 |
| CDKL1 | 0.851 | #2 |
| CDK20 | 0.851 | #4 |
| CDK9 | 0.811 | #7 |
| CDK17 | 0.806 | #5 |
| **CDKL2** | **0.632** | **#1** |
| CDKL3 | 0.523 | #8 |

CDKL2 still ranks #1 overall (0.617, 6/7 dimensions) — but **only because `substrate_overlap` 0.90 and `published_compensation` 0.85 both come from `PMID:38326557`**, the paper that already states CDKL2 compensates for CDKL5. The one computed dimension added since Phase 2 began actively ranks it near the bottom of its own family.

### What this does and does not mean

**It does not refute the hypothesis.** The published evidence for CDKL2 is substrate-level — Silvestre et al. show CDKL2 phosphorylates CDKL5 substrates in mouse brain — and that is a functional claim TM-score cannot address.

**There is a real methodological caveat, and it must not be used to wave the result away.** `alntmscore` is normalised by alignment length, and these proteins differ sharply in architecture: CDKL5 is ~960 aa with a large disordered C-terminal region, while CDK5 is ~292 aa and almost entirely kinase domain. A compact kinase aligning cleanly against CDKL5's kinase domain scores higher than a longer relative whose extra regions dilute the alignment. So this ordering may be measuring *"how much of this protein is a clean kinase domain"* rather than *"could it substitute functionally"*. That is a hypothesis about the metric, not an excuse — and it is testable by scoring the kinase domains alone, which is `OQ-10`.

**What it does mean, plainly:** dimension 2 is computed, non-circular, and it does not favour CDKL2. **Phase 2's success criterion is still not met**, and the position is now worse-specified than before: it is no longer that the computed evidence is missing, but that the computed evidence available points elsewhere. The project's central pairing rests, today, on one paper.

### Three invocation facts, verified against foldseek `463739e`

- **`easy-search`'s third positional is an output *path*, not a stream.** Passing the literal `stdout` creates a file named `stdout` in the working directory and prints only progress chatter — which is indistinguishable from "no alignment found". This is what `D-025`'s first implementation did, and it cost a false "no alignment" reading before anyone looked in the file.
- **`-e inf` is required for pairwise use.** The default E-value is a database-search threshold; we want two named proteins' similarity whether or not it clears significance against a background.
- **Output is scientific notation** (`6.320E-01`). Harmless for a plain `parse::<f64>()`, lethal for anything hand-rolled.

**Reverses if:** domain-restricted scoring (`OQ-10`) reverses the ordering, which would say the whole-protein metric was the wrong question rather than that CDKL2 is the wrong target.

> **Reversed the same day by `D-027`.** It did reverse. Restricted to the kinase domain, the three CDKL paralogs are the top three (CDKL1 0.980, CDKL3 0.960, CDKL2 0.959) and the CDKs fall below — and the whole→domain change correlates with kinase fraction, not fold similarity. **The ordering in the table above is an artifact of alignment-length normalisation and should not be cited.** What survives is narrower: dimension 2 does not *select* CDKL2 either, because every paralog in the family scores 0.889–0.980 and the measure cannot discriminate within a shared fold.

---

## D-027 — `OQ-10` resolved: `D-026`'s ordering was an artifact of alignment-length normalisation. Dimension 2 is now domain-restricted

**Decided 2026-10-23.** Withdraws `D-026`'s central claim and fixes the cause.

`D-026` reported that CDKL2 was the *least* structurally similar of CDKL5's paralogs (TM 0.632, lowest of nine) and flagged the possible cause as a hypothesis. The hypothesis was right, and it is now measured.

### The measurement

Each protein cut down to its UniProt-annotated kinase domain, then re-scored:

| paralog | whole | domain only | Δ | % of protein that is kinase domain |
|---|---|---|---|---|
| CDK5 | 0.912 | 0.913 | **+0.001** | 97% |
| CDK3 | 0.884 | 0.889 | +0.005 | 93% |
| CDK4 | 0.901 | 0.913 | +0.012 | 96% |
| CDK20 | 0.851 | 0.921 | +0.070 | 82% |
| CDK9 | 0.811 | 0.911 | +0.100 | 80% |
| CDK17 | 0.806 | 0.927 | +0.121 | 54% |
| CDKL1 | 0.851 | **0.980** | +0.129 | 80% |
| **CDKL2** | **0.632** | **0.959** | **+0.327** | 58% |
| CDKL3 | 0.523 | 0.960 | **+0.437** | 48% |

**Δ tracks kinase fraction, not fold similarity.** A protein that is 97% kinase domain barely moves; one that is 48% gains 0.437. CDKL5 itself is only **30%** kinase domain (285 of 960 residues), so every whole-protein comparison was dominated by how much non-kinase bulk the *other* protein carried. `alntmscore` is normalised by alignment length, and that is what it was reporting.

### What the corrected numbers say

Domain-restricted, the three CDKL paralogs are the top three — **CDKL1 0.980, CDKL3 0.960, CDKL2 0.959** — with the CDKs below at 0.889–0.927. That is the biologically expected ordering, and `D-026`'s inversion of it was an artifact.

**But dimension 2 still does not select CDKL2.** Every score is between 0.889 and 0.980: a spread of 0.09 across nine paralogs, all far above the 0.5 same-fold threshold. CDKL2 sits third, statistically indistinguishable from CDKL3 (0.960) and below CDKL1 (0.980). **Within a kinase family, domain-restricted fold similarity confirms "same fold" and cannot pick the right paralog.** That is a property of the measure, not a finding about CDKL2.

So the honest position on Phase 2's criterion is neither `D-026`'s ("computed evidence points away from CDKL2") nor the hoped-for one ("computed evidence supports CDKL2"). It is: **dimension 2 cannot carry that weight for a kinase family.** It is a useful filter — it would catch a paralog that does *not* share the fold — and a poor discriminator among ones that do.

### What changed in the code

- `dr_sources::uniprot` — domain-boundary lookup, matched by description rather than position, dropping features with unknown boundaries rather than defaulting them to 0.
- `foldseek::carve_domain` — writes a PDB containing only residues in range. PDB rather than mmCIF because its fixed columns make the filter unambiguous. An empty carve is an **error**, not an empty structure: wrong residue numbering would otherwise hand Foldseek two empty files and report "no shared fold" for two identical proteins.
- `foldseek::ComparisonBasis` — every summary states whether it is domain-restricted or whole-protein, with the ranges. 0.632 and 0.959 are both real numbers for CDKL5 vs CDKL2 and they answer different questions; a reader comparing two summaries must be able to see which they are looking at.
- Layer 1 restricts to the shared domain when both proteins have one, and falls back to whole-protein — recorded as such — when either lacks an annotation or a carve comes back empty.

**What this does not fix.** The domain is taken from UniProt's annotation, which is a curator's judgement about boundaries, not a structural alignment. A pair whose domains are annotated inconsistently would be compared over slightly different regions. The ranges are in the summary so that is visible.

**Reverses if:** nothing foreseeable. Comparing multi-domain proteins over a shared domain is the correct question; the whole-protein number is retained only as a labelled fallback.

---

## D-028 — Dimensions 2 and 7 never reached the end-to-end pipeline; Layer 1's local inputs are now one required argument

**Decided 2026-10-23.** A wiring defect, found while looking for the next piece of work rather than by any test.

Dimensions 2 (`D-025`, `D-027`) and 7 (`D-022`, `D-023`) were built, computed and written up. Neither was reachable from any command that produces a candidate.

### The defect

Layer 1 had three live entry points in a ladder, each filling the one below it with `None`:

```rust
run_live(f, case)                      -> run_live_with_redundancy(f, case, None)
run_live_with_redundancy(f, case, red) -> run_live_full(f, case, red, None)
run_live_full(f, case, red, dir)       -> the real thing
```

`dr_layer2::run_live_case` called the top of the ladder. So `dr layer2 run`, `dr layer3 run` and `dr bench run --live` scored every case with both dimensions `Unscored`, while `dr layer1 run` with the same flags scored them. CDKL5 came out **5/7, composite 0.615** through one entry point and **6/7, composite 0.653** through the other, with no error either way.

`--structures` and `--redundancy` are `global = true` on the clap `Cli`, but were read only inside the `layer1 run` arm. `dr layer3 run --structures ... --redundancy ...` therefore parsed both flags, printed `redundancy: 35108 paralog pairs loaded from ...`, and discarded them. **A flag that logs success and does nothing is worse than a flag that does not exist.**

### Where it surfaced in the output

In Slot 1 of the evidence contract. The emitted candidate for CDKL5 carried:

```
"statement": "Compensating paralog CDKL2 [NCBIGene:8999] for CDKL5 [NCBIGene:6792]
              (5/7 dimensions scored, composite 0.61; ceiling: Moderate ...)"
"confidence": 0.6149194711395567
```

where the same case under `dr layer1 run` was 6/7 and 0.653. The statement is a provenance claim about how much evidence backs the target, written into every emitted candidate, and it was understating it. Nothing was fabricated and no dimension was reported that had not been computed — invariant 5 and the `ARCHITECTURE.md` §3.1b honesty rule both held. The failure is in the opposite direction: **evidence that had been computed was silently dropped on the way to the report.**

### What changed

One `Layer1Inputs<'a>` struct holding `redundancy` and `structure_dir`, threaded as a **required** argument through `dr_layer1::run_live_full`, `dr_layer2::run_live_case` and `dr_layer3::run_live_case`. `run_live_with_redundancy` is deleted; `run_live` survives only as `run_live_full(.., Layer1Inputs::default())` for callers that genuinely have neither, chiefly tests. The CLI resolves both inputs once in `execute`, before the command match, so every arm gets the same bundle.

The inputs are a separate argument rather than fields on `Layer2Config` deliberately: `Layer2Config` is `Default`-constructed in several places, and a defaulted field is precisely the mechanism that caused this.

### Why it was not caught, and what now catches it

No test could have. Both paths compiled, both produced well-formed reports, and the difference was a number no test asserted across both entry points. Dimension 2 and 7 each have real-data tests, and they exercise the `layer1` path.

Making the argument required stops this exact mistake but not the next one: a pipeline caller can satisfy the compiler with `Layer1Inputs::default()` and reintroduce the same silent drop. That is a source-level invariant, so `crates/layer2/tests/layer1_inputs_are_threaded.rs` asserts it at source level — no occurrence of `Layer1Inputs::default()` in non-test code under `crates/layer2/src` or `crates/layer3/src`. It has a second test asserting it actually reads the sources, because a wrong path would make it pass having read nothing, and it was mutation-checked in both directions.

### What the fix did and did not change

**Did:** Slot 1 confidence and statement on the CDKL5 candidate, through `layer2`, `layer3` and `bench`. Paralog ordering below rank 4 also moves — CDK17 goes #7 → #5 once its domain-restricted TM-score (0.927) is counted.

**Did not:** any benchmark metric on the anchor set. `dr bench run --matrix-baseline ... --live` is byte-identical with and without the flags: 2 ran, 0 abstentions, recall@1 50.0%, MRR 0.500, 0 differentiating pairs. The harness scores emission and ranking of *compounds*; dimensions 2 and 7 change a target's composite, and on this case they do not change which three targets reach Layer 2 or which compounds clear four slots. So the earlier framing — "every benchmark number in the repo was computed with dimensions 2 and 7 unscored" — is literally true and materially misleading: the numbers were computed on an understated Slot 1, and they are the same numbers.

**Also did not change: the generated set.** Run both ways on 2026-10-23, 100% abstention, recall@1 0.0%, MRR 0.000, 19 negatives rejected, 0 false positives, 0 emissions, 0 differentiating pairs — the same figures either way. `--structures` staged 97 files, so dimension 2 genuinely ran across the set through the `bench` path rather than being skipped. The two runs did not attempt the same entries (14 ran without the flags, 15 with), but the with-flags set is a strict superset and **every entry that ran in both returned the same status**, so the comparison holds: dimensions 2 and 7 move a target's composite and change no metric the harness reports.

**The entry-count difference is itself the `OQ-11` problem.** `dr_sources::http` builds one `reqwest::Client` with a 60 s timeout and **no retry, no backoff and no concurrency cap**. Three live runs of the identical 16-entry set on 2026-10-23 produced **0, 14 and 15 entries run**, the failures all at the first HGNC call (`error sending request for url (https://rest.genenames.org/fetch/symbol/...)`), against 16 of 16 on 2026-10-22. A direct `curl` of a failing URL returns 200 in 1.3 s.

The first of those runs failed all 16, and I checked rather than assumed that this change was not the cause: entry BM-M001 (DMD) failed at HGNC before any structure or redundancy work could run, and its `--structures` directory was still empty afterwards — no AlphaFold model was ever fetched. The anchor set runs clean with the flags.

So **the generated-set result is not currently reproducible run to run**, and that is independent of this change. Opened as **`OQ-11`**: coverage depends on whether an upstream host felt like answering, and a transient refusal becomes a hard `FAILED` entry. Blocks cohort-scale work (`OQ-3`) and any specificity claim resting on a particular negative count.

**Reverses if:** nothing foreseeable. The alternative — keeping a short entry point that defaults the inputs — is the defect.

---

## D-029 — `OQ-11` resolved: requests retry with exponential backoff; no concurrency cap, no stale-cache fallback

**Decided 2026-10-23.**

`OQ-11` asked which of three mitigations was right. The observed failure decides it: requests are issued **sequentially** by one process, so the problem was never our concurrency. Three runs of the same 16-entry set on 2026-10-23 ran **0, 14 and 15** entries, every failure at the first HGNC call, while a direct `curl` of a failing URL returned 200 in 1.3 s. A host was refusing for a few seconds and a single attempt per request turned that into permanent, silent coverage loss.

**Chosen:** retry with exponential backoff. 4 attempts, waiting 0.5 s, 1 s, 2 s — 3.5 s of patience, asserted by a test so it cannot drift silently. `Retry-After` is honoured when it is an integer number of seconds, capped by `max_backoff` so a `Retry-After: 3600` cannot stall a run.

**Rejected — a politeness delay before every request.** It would slow every cache-cold run to pay for a condition that is intermittent, and the failures were not rate-shaped: the very first request of a run failed.

**Rejected — a stale-cache fallback.** Serving an earlier day's response when today's host is down would make a report's provenance disagree with its query date while still claiming invariant 4. If the host is unreachable the run fails and says so.

### Three properties the implementation must keep, each with a test

1. **A real answer is never retried.** Only transport failures and `408/425/429/500/502/503/504`. A 404 is a result — `openfda` reads it as "this drug has no SPL label" — and `a_404_is_an_answer_and_is_never_retried` asserts exactly one request is made. 400 is our own bug; retrying it hides it.
2. **A failed fetch is never cached.** `a_failed_fetch_is_never_written_to_the_cache` asserts the cache is empty after a 503 run out of attempts. An error page filed under `(source, query, date)` would be served to every later run as the answer.
3. **Retries are observable.** The attempt count rides in `FetchError::Status { attempts }` and the new `FetchError::Unavailable { attempts, reason }`, so a report says "unreachable after 4 attempts" rather than implying the record does not exist. `Unavailable` is separate from `Http` because the distinction is actionable: it means the run is *short of data*, not wrong about it.

### Verified, after the fix

The same 16-entry generated set, live, with the retry in place: **16 of 16 ran, 0 failed.** Four runs of the identical set on 2026-10-23:

| | entries run | failed |
|---|---|---|
| no retry, attempt 1 | 0 | 16 |
| no retry, attempt 2 | 14 | 2 |
| no retry, attempt 3 | 15 | 1 |
| **with retry (`D-029`)** | **16** | **0** |

Coverage went from "depends on the weather" to complete, and the derived figures stopped moving with it: 13 positives scored and 19 negatives, against 12 and 18 on the best pre-fix run. Abstention stays 100% and recall@1 stays 0.0% — the retry fixed *whether the pipeline got to run*, not what it concluded, which is the correct scope for a transport fix.

Backoff is plain exponential with **no jitter**, which is unusual and deliberate: there is no concurrent fan-out to de-synchronise, and a deterministic schedule is one less source of run-to-run variation in a project whose cache is keyed on reproducibility. Tests inject a zero-delay policy via `Fetcher::with_retry_policy`, so they assert the behaviour rather than the wall clock.

**Reverses if:** the pipeline ever fans out concurrently, at which point a per-host concurrency cap and jittered backoff both become necessary and this decision should be revisited rather than extended.

---

## D-030 — Phase 2's success criterion is **not decidable** for CDKL5 on this instrument

> **Superseded in part by `D-047` (2026-11-05).** The measurement below reproduces exactly; the
> comparison it rests on does not. CDKL1's 0.5837 and CDKL2's 0.5423 are means over different
> subsets of the seven dimensions, and the intervals those subsets pin the real composite to
> overlap by **0.346**. The criterion is not met *and* not failed — this arm of the ablation
> orders almost nothing. Everything else in this record stands, including the prohibition on
> tuning weights and the conclusion that dimension 7 is what would settle it.

**Decided 2026-10-23.** The first direct measurement of the criterion `ARCHITECTURE.md` §9 has carried since v0.2.

The criterion: *"on CDKL5 input, CDKL2 ranks top paralog on **computed** evidence rather than **cited** evidence."* Everything built in sessions 8–9 was aimed at it and nothing had tested it. `bench/ablation/dimension_ablation.py` does, by recomputing `composite_score()` over the emitted Layer 1 JSON with dimensions withheld. It self-checks first: all 26 CDKL5 composites reproduce the Rust exactly, or it refuses to print an ablation.

CDKL2 has **two** `primary`-tier dimensions, not one — `substrate_overlap` 0.900 and `published_compensation` 0.850, its two highest scores.

### The result

| test | what it asks | CDKL2 |
|---|---|---|
| A. drop `published_compensation` for all | if dimension 6 had never been built | **holds #1** (0.614) |
| B. each candidate keeps only its own non-cited dimensions | **the criterion** | **falls to #2**, behind CDKL1 0.584 vs 0.542 |
| C. drop dimensions 3 and 6 for all | neither dimension exists for anyone | falls to #15, CDK5 #1 |

**B is the criterion and the answer is no.** On computed evidence alone the pipeline prefers **CDKL1**. CDKL2's top rank rests on two hand-read papers, and the load-bearing one is `substrate_overlap`, not the co-citation dimension — test A shows dropping dimension 6 alone leaves CDKL2 #1, because its rivals lose their dimension-6 scores too.

### Test C was my first design and it was wrong

C drops the same two dimensions for every candidate, and that discards *computed* results. CDK5's `published_compensation` is **0.0000 at `database` tier** — PubTator was queried and found no co-citation, which `D-015` makes a scored negative, not an absent measurement. Removing it deletes the finding that CDK5 has no published compensation, and inflates CDK5's mean from 0.486 to 0.703 because unscored dimensions leave the denominator rather than scoring zero. C is retained in the script, labelled, because "what if we had never built these dimensions" is a fair question — but it is not this one, and reporting its "CDKL2 #15" as the headline would have been a much worse error than `D-026`.

### Why CDKL1 wins, which is not a fact about CDKL1

The margin is **0.042**, and it is manufactured by the scoring rule. CDKL2's `knockout_phenotype_overlap` was measured at 0.125; CDKL1's was never measured.

| CDKL2, computed only | composite | rank |
|---|---|---|
| as scored, knockout = 0.125 | 0.5423 | #2 |
| with knockout **unmeasured** | **0.6258** | **#1** |

Measuring that dimension and getting a low number costs CDKL2 **0.0835 and the top slot**. Excluding unscored dimensions from the denominator was the right call against fabricating zeros, but it means **a measured-low dimension is strictly worse than an unmeasured one** — the rule rewards ignorance about the candidate we know most about. Recorded as **`OQ-12`**; it is a scoring-design question, not a bug to patch in passing, and it affects every ranking the system produces.

**Resolved 2026-11-05 (`D-047`).** The composite is an interval over all seven dimensions rather than a mean over the scored ones, so measuring a dimension can only narrow it — the floor never falls and the ceiling never rises, whatever value comes back. The same ablation under that arithmetic: CDKL2's floor goes 0.3254 → **0.3129** when the knockout measurement is forgotten, while the point estimate rises to 0.6258. The number that moved up was the one that is not a comparison.

### ADSS1 cannot be tested this way

Ensembl returns exactly **one** human paralog for ADSS1, so "ranks top paralog" is vacuous there — ADSS2 is #1 in a field of one, under every ablation. ADSS2 does hold **0.772 on computed evidence alone**, which is a meaningful score and not a meaningful ranking. (`D-047`, 2026-11-05: as an interval, ADSS2 is 0.791 over `[0.712, 0.812]` with 10% of the weight unmeasured, and the report now says "decided, in a field of one" rather than printing a rank.) The anchor that was supposed to be the easy case cannot exercise the criterion at all.

### Where this leaves Phase 2

Half the criterion is untestable (ADSS1) and the other half ~~fails~~ **is not decidable** (CDKL5, `D-047`). The two dimensions built to meet it behave as `D-027` predicted: dimension 2 cannot discriminate within a kinase family, and dimension 7 is `NotInformative` for CDKL5 because no fitness screen can see a neuronal phenotype (`D-024`). **The dimension that would settle it is 7, and it needs `OQ-9`'s assay — an experiment, not a download.** Nothing else in the current design will move CDKL2 above CDKL1 on computed evidence, and tuning weights until it does would be fitting the scorer to a conclusion.

**Reverses if:** `OQ-9`'s assay runs and scores dimension 7 for CDKL5/CDKL2, or `OQ-12` changes how unmeasured dimensions affect a composite. Both change the arithmetic honestly; neither is a certainty of direction.

---

## D-031 — Abstention says where it stopped; the measurement contradicts why we said recall was zero

**Decided 2026-10-23.** Opens `OQ-13` and `OQ-14`, and corrects an attribution in `CLAUDE.md` and `docs/worklog.md`.

### The defect

The harness reduced every abstention to one bit: `abstained: report.emitted_candidates.is_empty()`. Three different outcomes arrived identically — Layer 1 ranked no target, a target was believed in and no engine could offer it a compound, or compounds existed and the four-slot contract rejected all of them. `WithheldCandidate::missing_slots` already recorded which slot failed, and `dr_layer3::run_live_case` already returned `(l1, l2, l3)` while the CLI kept only `l3`. **The diagnosis existed at runtime and was thrown away** — the same shape as `D-028`, one layer up.

So `D-010` made abstention a first-class verdict, and the harness then reported it as a verdict that could not say why.

### What changed

`Layer3Report` carries `layer1_targets` and `targets_examined`, so a report is a self-contained account of its own run. Neither is `#[serde(default)]`: a default of 0 would silently reclassify an older report as "Layer 1 abstained", which is this project's recurring failure mode. `EntryStatus::Ran { abstained: bool }` became `Ran { outcome: RunOutcome }` over `Emitted { count }` / `Abstained { stage }`, with `AbstentionStage` as `NoTarget` / `NoCompound { targets_examined }` / `AllWithheld { per-slot counts, hazard_keywords_missing }`.

### The measurement, live on the generated set

16 of 16 ran, 100% abstention — the same headline as before, now broken down:

| where it stopped | entries |
|---|---|
| `NoTarget` — Layer 1 ranked nothing | 5 (IDUA ×3, FXN, PIGT) |
| `NoCompound` — target believed, no compound offered | **0** |
| `AllWithheld` — compounds found, contract rejected all | **11** |

Across those 11, **1,242 candidate compounds** were considered:

| slot | candidates missing it | share |
|---|---|---|
| 1 target justification | 0 | 0.0% |
| 2 compound→target | 1,194 | 96.1% |
| **3 tissue context** | **1,242** | **100.0%** |
| 4 safety direction | 0 | 0.0% |

**Slot 3 blocked every candidate in all 11 entries.** Slots 1 and 4 never failed once.

### The attribution that was wrong

`CLAUDE.md` and `docs/worklog.md` both say recall on this set is 0% because *"its positives are curated MATRIX indications — enzyme replacement, gene therapy, symptomatic agents — none reachable by a paralog-compensation route."*

That sentence is true about the **labels** and it does not explain the **run**. It implies we emitted paralog-route candidates that failed to match the labelled drugs. We emitted nothing at all, and unlabeled emissions were 0, so the label-mismatch question was never reached. Two separate populations — "what we emitted" and "what the labels contain" — collapsed into one explanation. That is `D-019`'s error a third time, now in prose rather than SQL.

What actually stopped the run is a documentation failure on our side, and it is specific. Taking BM-M001 (Duchenne) as the worked example: Layer 1 ranked **36** targets and put **UTRN** at the top, which is the textbook compensating paralog for dystrophin — the biology was right. 99 compounds were then considered and all 99 withheld:

- **96 failed Slot 2.** Engine L found the relation and could not quantify it: *"PubTator 3 relation PositiveCorrelate on UTRN has 1 paper(s) but no extracted quantitative fold-change / effect size."* `D-013` established that relations carry a publication count, not an effect size; filling Slot 2 needs the paper read. That is exactly what the PaperQA2 sidecar was for, and `D-021` closed it as "moot" because Engine L passed its week-one test on two hand-read anchors. **At scale it is not moot** (`OQ-13`).
- **The remaining 3 failed Slot 3.** These came from Engine S with real L1000 effect sizes, withheld because the signatures are cancer-cell-line only and the target tissue is skeletal muscle. That is `D-017`'s strict tissue withholding working as designed (`OQ-14`).

So the two engines fail in complementary ways and neither can complete four slots for any non-anchor disease. **The anchors clear the bar only because a human read Cheng 2022 and Silvestre 2024, and because a Rarebase NGN2 neuron screen exists for CDKL5.** Remove the hand-read inputs and the pipeline abstains everywhere — which is `D-030`'s finding arriving by a second, independent route.

### A hypothesis of mine that was wrong, and what checking it found

I expected Slot 4 to be the hidden cause: it fails closed outside the seizure and myopathy families (`D-020`), so an abstention could have reflected our keyword table rather than the evidence. **Measured: 0 of 1,242.** `hazard_keywords_missing` was false for all 16 entries.

The reason is worth recording, because it is a blind spot rather than a success. `derive_phenotype_hazard_keywords` triggers on `tissues.contains("brain")` or `tissues.contains("muscle")`, and the generator only admits cases with brain or skeletal-muscle tissue — it declined 5 for having neither. The generated cases are 14 brain + 2 skeletal muscle. **The only cases the benchmark admits are exactly the two families the hazard table covers, so this benchmark cannot exercise `OQ-6` at all.** "19 negatives rejected, 0 false positives" was earned on a set where Slot 4 is always evaluable. The figure stands; its scope is narrower than it looked, and nothing in the repo said so.

**Reverses if:** nothing foreseeable. The one-bit abstention is the defect.

---

## D-032 — Tissue is a typed concept, not a string; invariant 3 applies to it and nobody had said so

**Decided 2026-10-24.** Promotes a new invariant 6 in `CLAUDE.md`. Does not resolve `OQ-14`.

### The defect

Three crates each decided "is this evidence from the right tissue?" by comparing two strings, in six places, with four different rules:

| site | rule |
|---|---|
| `layer2/src/signature.rs` (screens) | `target.contains(keyword)` over a hand-written `tissue_keywords` list |
| `layer2/src/signature.rs` (LINCS) | `target.contains(signature_tissue)` |
| `layer2/src/signature.rs` (`recommend_cell_model`) | `target.contains("brain") \|\| target.contains("cortex") \|\| ...` |
| `layer1/src/lib.rs` (`fitness_readout_is_relevant`) | substring scan for `brain`/`muscle`/`nerve`/`neuro` |
| `layer3/src/tissue.rs` (`context_matches_target_tissues`) | substring both directions |
| `layer3/src/tissue.rs` (delivery profile) | `contains("brain") \|\| contains("cortex")` |

The vocabularies on the two sides of those comparisons are different and were never reconciled. GTEx names a tissue `Organ_Subregion` — `Brain_Cortex`, `Muscle_Skeletal`, `Kidney_Cortex`. SigCom LINCS names it with a UBERON label — `central nervous system`, `skin of body`, `prostate gland`. Nothing in either vocabulary is a substring of the other.

This is invariant 3 — *genes are accessions, not strings* — with the word "gene" swapped out. The project had already paid for that lesson twice (paralog ambiguity, and the `ADSS`→`ADSS2` rename), written it down as an invariant, and enforced it in the type system with `GeneRef`. Tissue had the identical defect, carried the identical risk, and no invariant named it, so six call sites reinvented it badly.

### Three bugs, each verified by direct comparison before being claimed

**1. A brain case could never accept any LINCS measurement.** `"brain_cortex".contains("central nervous system")` is false, and will be false for every brain subregion GTEx names. The cache holds 6 signatures labelled `central nervous system`, 5 of them in cell line `NEU`. They were being filed as unrelated cancer lines.

**2. `Kidney_Cortex` was classified as brain.** Two sites tested `contains("cortex")`. GTEx has a kidney subregion by that name, so a renal case was read as neurological — `recommend_cell_model` would have proposed cortical neurons, and the delivery-profile check would have demanded blood-brain-barrier penetration of a drug that needs to reach a kidney.

**3. Heart was folded into skeletal muscle.** `layer3/src/tissue.rs` computed `wants_muscle` by `contains("muscle")`, which `Heart_Left_Ventricle` does not contain, while `cardiac muscle` evidence would satisfy a `Muscle_Skeletal` case through the reverse containment. One case in the set names `Heart_Left_Ventricle`.

Plus two fail-opens of the `D-020` shape: the screen rule began `target_tissues.is_empty() || ...` and `context_matches_target_tissues` returned `true` on an empty list. **A case whose target tissue we do not know was credited with tissue context.** That is Slot 3 reporting a pass on a check it did not evaluate, which `D-020` fixed in Slot 4 and which had an unnoticed twin in Slot 3.

### The measurement

Counted on the live cache, 2026-10-24: **156** cached SigCom LINCS signature objects carrying **15** distinct `meta.tissue` labels, against the **5** distinct `target_tissues` strings that appear across all 18 case files.

**The old rule matched 0 of 156.** Not rarely — never. Two disjoint vocabularies compared by substring is a check structurally incapable of returning true, and it had been sitting inside the Slot 3 gate that `D-031` measured blocking 1,242 of 1,242 candidates. `crates/core/tests/tissue_is_not_a_string.rs::the_old_rule_could_not_match_one_single_cached_signature` pins the inventory and the zero.

Under the new rule a brain case reaches exactly the 6 `central nervous system` signatures and none of the 33 lung or 26 breast ones. All 15 observed labels are in the vocabulary — 13 resolve to a `Tissue`, and `epithelium` (4) and `connective tissue` (2) resolve to `TooCoarse`, which never matches.

### What changed

`crates/core/src/tissue.rs`: `Tissue` as a closed enum of 17 categories; `classify()` returning `Classified::{Known, TooCoarse, Unknown}`; `match_evidence()` returning `TissueMatch` with **six** states — `Match`, `Mismatch`, `EvidenceTooCoarse`, `UnknownEvidence`, `UnknownTarget`, `NoTargetTissue`. Only `Match` satisfies Slot 3.

Six states rather than a bool because *an unrecognised vocabulary term and a genuine biological mismatch are different claims, and only the second is about biology*. The first is a statement about our table, it is actionable, and collapsing it into "false" is what hid bug 1 for as long as it was hidden. Same reasoning as `D-031`'s `AbstentionStage` and `D-023`'s `NotInformative`, which is now three instances of one pattern.

Matching uses each vocabulary's structure instead of searching for substrings: GTEx's organ is the first underscore-delimited token, so `Kidney_Cortex` resolves by `kidney` and never consults `cortex`. Bare `cortex` in prose resolves to nothing at all, deliberately — it is ambiguous between two organs and a guess there is a wrong answer dressed as an answer. `Tissue::fitness_readout_is_informative()` and `needs_bbb_penetration()` replace the substring scans and now cover heart, which the old brain/muscle/nerve/neuro scan missed; `D-024`'s rule that a fitness null never counts against a post-mitotic target therefore applies to cardiac targets without anyone having to remember to add the word.

### What this does and does not buy

**Measured 2026-10-24, and I had predicted this wrong.** When this record was first written I said the fix was "not an emission" and that I could not show the bug cost a specific candidate — reasoning that the cached `NEU` signatures identify perturbations by `BRD-…` broad IDs, so Engine S would discard them before the tissue gate. **Engine S does not discard them.** The tissue comparison was the only thing holding them back.

Controlled A/B on the generated set, the pre-fix binary (`826ac7f`) and the post-fix binary run against the **same warm cache** so retrieval is held constant:

| | pre-fix | post-fix |
|---|---|---|
| abstention | **16 of 16 = 100%** | **13 of 16 = 81.2%** |
| where it stopped | 5 `NoTarget`, 0 `NoCompound`, **11 `AllWithheld`** | 5 `NoTarget`, 0 `NoCompound`, **8 `AllWithheld`** |
| emissions | **0** | **3** |

Three entries stopped abstaining — **BM-M011** cerebrotendinous xanthomatosis (CYP27A1), **BM-M029** corpus callosum agenesis with neuropathy (SLC12A6), **BM-M032** autosomal recessive Parkinson 14 (PLA2G6) — between them 700 candidates previously blocked with Slot 3 at 100%. **All three came through on `central nervous system` signatures**, two in cell line `NEU` and one in `YH13`: exactly the labels the old rule provably could not match. Every other entry is identical between the two arms, so the attribution is not an inference from a diff.

The control run matters because the first post-fix run wrote 1,285 new PubTator cache files and is therefore **not** a clean comparison against the 2026-10-23 figures. Two entries moved on retrieval alone — BM-M020 (SERPINC1) 71 → **764** candidates considered and BM-M001 (Duchenne) 99 → 100 — and **both moved identically in the pre-fix arm**, which is how they are known to be retrieval drift rather than this change. Recall stays 0%, false positives stay 0 of 19.

The anchor benchmark is byte-identical before and after, which says the working path is undisturbed and nothing more.

### What came through the gate is not a result to celebrate

The three emissions are `BRD-A32241587`, `PD-0325901` and `BRD-K36651625`. Two are Broad screening-library identifiers naming no drug, and this project exists to return **already-approved drugs**. Opening Slot 3 exposed two further defects that 100% abstention had been hiding — `D-033` (Slot 2's L1000 effect size is a rank artifact) and `D-034` (nothing anywhere checks that a candidate is a drug, and Slot 4 passes for a compound with no label). **`D-032` is correct and those two are the reason the new emissions must not be read as progress.**

### What nothing breaking means here

254 tests pass and **no pre-existing test failed** when three wrong behaviours were corrected. The snapshot suite had nothing exercising a kidney case, a cardiac case, or an empty tissue list, so all three were invisible to it. `crates/core/tests/tissue_is_not_a_string.rs` pins each as a case that cannot come back, including a symmetry test — the original rule was asymmetric containment, where swapping the arguments changed the answer, and that asymmetry is the bug in its purest form.

**Reverses if:** nothing foreseeable for the typed concept. The specific category list will need extending; `Unknown` is loud by design so that extension is prompted by a measurement rather than by a silent false.

---

## D-033 — Slot 2's L1000 "effect size" is a rank artifact, not a measurement

**Found 2026-10-24**, by looking at what `D-032` let through. Violates invariant 1 and the never-fabricate rule. **Fixed 2026-10-29** by rejecting the statistic as an effect size (see "What was fixed" at the end); obtaining a real per-gene fold change remains open as `OQ-16`.

### The defect

Every Engine S / L1000 candidate reports the same effect size. In the BM-M011 report: the emitted candidate is `3.32x (log2FC=+1.73)`, and so are all three withheld L1000 candidates beside it — `z=1.73` four times out of four.

It is not hardcoded, which is what makes it dangerous. The chain:

1. `url::enrich_rank_body` posts `{"entities": [entity_uuid], ...}` to `POST /data-api/api/v1/enrich/rank`. Its own doc comment says *"single-gene rank enrichment"*. **One gene.**
2. The response's `zscore` is a rank-based enrichment statistic over that query set. For a one-element set it is a function of where that gene falls in the signature's ranking, and it saturates: across 348 cached hits there are **74 distinct values, every one in a band near ±1.72–1.73**, just under √3 = 1.7320508. One value, `±1.7319103045625566`, recurs **42 times for each sign, identical to 16 decimal places**. A continuous statistic does not repeat exactly 42 times unless it is determined by rank position alone.
3. `signature.rs` passes `rank_hit.zscore` into `MeasuredEffect::new(compound, target, log2_fold_change, ...)` — third parameter, named `log2_fold_change`.
4. `MeasuredEffect::fold_change()` returns `self.log2_fold_change.exp2()`. So `2^1.7319 = 3.3217`, and **every L1000 candidate in the system reports ≈3.3x**.

The number carries no information about the magnitude of the compound's effect on the target. Two perturbations with completely different real fold changes receive the same 3.32x, because the quantity being exponentiated is not a fold change.

This is worse than an empty slot. Invariant 1 requires Slot 2 to carry "compound→target effect **with an effect size** and citation", and an empty slot *blocks emission* by design. A rank statistic dressed as a 3.3-fold change satisfies the gate while telling us nothing, and it does it with a citation attached, which is precisely the shape the scientific-honesty rule names: *"If a PMID, accession or effect size is not in hand from an actual retrieval, it does not go in the output."* The effect size was not in hand.

### We had already written this lesson down about a different route

`CLAUDE.md` says the ADSS1 cytotoxic-noise result *"came from the open Enrichr route returning signature membership instead of fold-change and q-values."* That warning was recorded about the route we then replaced. **The replacement has the same flaw**, because the lesson was filed against an instance rather than against the class: an enrichment API answers "is this gene unusually ranked in this signature", and we keep asking it "by how much did this compound change this gene". No endpoint the client knows — `entity_by_symbol`, `enrich_rank`, `signature_by_id` — returns a per-gene value, and **0 of the cached responses contain a fold-change field of any kind**. Slot 2 has never had a real L1000 effect size.

### Why it surfaced only now

`D-031` measured Slot 2 blocking 1,194 of 1,242 candidates and Slot 3 blocking 1,242 of 1,242. The 1,194 were Engine L candidates failing honestly: relation found, no number. The Engine S candidates were never counted against Slot 2 **because they "had" a number** — this one. They then died at Slot 3 for a reason that turned out to be a bug, so nothing emitted, so nobody looked at the number. `D-032` opened Slot 3 and the first three candidates through carried it.

Two gates were broken in a way that cancelled out. That is the third time in this project a defect has been masked by a second defect downstream (`D-028` behind the entry-point ladder, `D-031` behind the one-bit abstention).

### The fix is a judgement call, so it is not made here

- **Reject the rank z as an effect size.** Honest and immediate: `MeasuredEffect` stops accepting it, Engine S candidates fail Slot 2 explicitly, and the generated set returns to **100% abstention** with `AllWithheld` naming Slot 2. The three emissions disappear. This is the invariant-compliant state and it is a *worse-looking* metric that is a *more honest* one.
- **Obtain real per-gene fold changes.** The correct answer and more work: L1000 level-5 signatures hold per-gene z-scores, but not at any endpoint this client speaks to, and `D-029`'s cache contract means a new route is a new source with its own query dates. Note the `lm=0,bing=1` tier for our paralog targets still applies on top (`CLAUDE.md`), so even a real number is an inference tier, not a direct measurement.
- **Keep it, relabelled, as a ranking signal only.** The rank z is a legitimate answer to "is this gene unusually moved by this compound" and could inform ordering without filling Slot 2. This needs care: invariant 5 bars it from becoming a score, and `D-007`-style separation says a prior must not be laundered into mechanistic evidence.

**Recommended: the first, now, and the second as the real repair.** An effect size that is structurally incapable of varying with the effect is not a measurement, and the contract says an unfilled slot blocks emission rather than lowering a score. Do not keep the current behaviour merely because it is the only thing producing emissions.

**Reverses if:** the SigCom rank `zscore` turns out to carry per-gene magnitude after all. Checked as far as the cached payloads allow and it does not; a reading of the API's own definition would settle it.

### What was fixed, 2026-10-29

Option one, as recommended, after the user chose "stop the misuse now" over hunting for real fold changes in this pass. The route to real per-gene magnitudes stays open as `OQ-16`.

**The strongest part of the fix is a compile error, and it is on the source rather than the destination.** `SigComRankHit.zscore` is now an `EnrichmentZ` newtype, not an `f64`. Reintroducing the original line verbatim gives:

```
error[E0308]: mismatched types
  --> crates/layer2/src/signature.rs:369
   |     expected `f64`, found `EnrichmentZ`
```

Typing `MeasuredEffect`'s parameter instead would have left `Log2FoldChange::new(zscore)` writable. Typing the source means the conversion has nowhere to happen. `EnrichmentZ` exposes `raw()` for display and `is_up()` for sign, and no arithmetic. Its doc comment carries the measurement that condemned it: 348 cached hits, 74 distinct values near ±1.72–1.73, `±1.7319103045625566` recurring 42 times per sign to 16 decimals.

**`EffectEvidence` replaces the bare `MeasuredEffect`** on a signature hit — `Quantified(MeasuredEffect)` or `DirectionOnly { direction, statistic, provenance }`. Two states rather than an `Option` because the second one *carries* something: the direction is real, the statistic string names what was actually retrieved, and the provenance records that we asked. Only `Quantified` can fill Slot 2, enforced at the one call site in `layer3`. This is the same shape as `TissueMatch` and `AbstentionStage` — the house pattern for "ways of having no answer are not one value".

Three consequences worth recording because each was a judgement call:

- **Direction now comes from SigCom's own `direction`/`type` fields**, not from the sign of the z. The old code reached the right answer by treating the statistic as a fold change — same answer, wrong reason, and the habit is the thing being removed. A hit with `direction: 0` and an unusable `type` now yields *no* direction rather than defaulting to one.
- **`DirectionOnly` carries provenance.** The compiler flagged `prov` as unused the moment the `MeasuredEffect` stopped being built, which would have silently dropped the source and query date. Invariant 4 is about the query, not about whether we liked the answer; without it, "we asked and got no magnitude" is indistinguishable from "we never asked".
- **`evaluate_tissue_context` now takes `(&str, &Provenance)`** instead of the effect. That is all it ever read, and Slot 3 must stay assessable for a hit with no magnitude.

**CSV effect-size columns are left empty** for a `DirectionOnly` hit, with the tier column reading `direction_only_no_effect_size`. An empty cell is a truthful answer to "what was the effect size"; `3.32x` was not.

**A test told us something.** `slot2_effects` in the Engine S end-to-end test dropped 3 → 2: metformin and imeglimin keep their hand-read primary-literature effect sizes, resveratrol the LINCS hit contributes nothing. The intended change arrived as a test failure, which is the right way round. The L1000-tier assertion was kept rather than deleted — it now checks the tier survives *inside* the statistic string, so removing the bogus effect size does not quietly lose the tier with it.

**Measured, and it is more complete than expected.** Anchor benchmark **byte-identical**: both anchors still emit, 0% abstention, allopurinol at rank 1. Predicted before measuring, because allopurinol's Slot 2 comes from the Rarebase NGN2 direct screen and metformin's from hand-read primary literature, neither of which touches the LINCS rank path.

On the generated set, against the `D-034` arm on the same warm cache:

| | + `D-034` | + this fix |
|---|---|---|
| entries run | 16 | 15 (1 failed, see below) |
| abstention | 100% | 100% |
| emissions | 0 | 0 |
| entries where **some** candidate carried a Slot 2 effect size | **11 of 11** | **0 of 10** |

**Every Slot 2 fill in the generated set was the artifact — 42 of them, and not a subset.** After the fix `slot2_missing == considered` in every entry without exception; before, 3 or 6 candidates per entry carried an effect size, which is exactly `--sigcom-limit 3` times the number of targets. So each L1000 signature produced precisely one fake fill, and the claim "Slot 2 has never held a real L1000 effect size" is now measured at the benchmark level rather than inferred from cache inspection. Spot-checked directly on BM-M011: **0 of 59** withheld candidates carry a non-empty `fold_change` or `log2_fc` column.

The headline metrics do not move because `D-034` had already taken the emissions to zero. That is the honest reading: **these two fixes are independently sufficient to stop all three emissions, and this one is the reason the remaining withholding is now correctly attributed.** Before it, Engine S candidates were not counted against Slot 2 at all — they "had" a number — which is why `D-031`'s 1,194-of-1,242 figure understated the Slot 2 gap.

**One entry regressed for an unrelated reason.** BM-M032 (PLA2G6) failed with `malformed JSON from SigCom LINCS: EOF while parsing a value at line 1 column 0`. `D-029`'s retry covers transport failures and a fixed status-code list; a 200 response with an empty body is neither, so it is not retried. This is retrieval weather of the kind `D-032` warned about, not a consequence of this change — the same entry ran 568 candidates in the previous arm. Worth its own fix; not made here.

259 tests pass (4 new, in `crates/layer2/tests/rank_statistic_is_not_an_effect_size.rs`, including a source-level guard that scans each `MeasuredEffect::new(` argument list with balanced-paren matching and fails if `zscore` or `.raw()` appears inside one). The guard asserts it checked at least one call site, so it cannot drift into vacuity.

**Reverses if:** as above, unchanged.

---

## D-089 — EMA's report is downloaded, and the two L1000 reference files are carried in the program

**Date:** 2026-12-17. **Decided by:** the human, to reduce the choices a run asks for.

**Decision.**

- A run given no non-US approvals file downloads EMA's medicines report (`dr_sources::ema::download`), keeps it in the cache with its SHA-256 under `(source, url, date)`, and says on stderr and in the run's notes that it did. A failed download is said and leaves the register not loaded; it never fails the run. `--no-ema` turns it off; `--ema <file>` still names a copy. `layer3` and `bench` commands download; no other command does.
- GEO's `GSE92742_Broad_LINCS_cell_info.txt.gz` (fetched 2026-11-06) and `GSE92742_Broad_LINCS_gene_info.txt.gz` are in `crates/sources/builtin/` and compiled into the program. A run given neither file reads them (`InputSpec::built_in_l1000`). A recorded run from before this reads back with both flags off, as it ran.
- The console's Evidence step no longer asks about the three. It lists them under "Built in", and a file of the same role in the data library can be chosen in its place. The transfer threshold is always shown.

- The AbbVie 36K paralog screen (Flister 2024, Table S2, NCI-H1299, 35,108 pairs, as extracted 2026-10-22) is in `crates/sources/builtin/` and compiled in; the human said on 2026-12-17 that it may ship with releases. `--no-redundancy` turns it off and `--redundancy <file>` names another (`InputSpec::built_in_paralog_screen`).
- **The transfer threshold defaults to 0.05** (`dr_core::transfer::DEFAULT_TRANSFER_THRESHOLD`; the human's choice on my recommendation, 2026-12-17, superseding `D-058`'s "no default"). Of `D-063`'s weights it admits brain 0.053 and skeletal muscle 0.089, where a second tumour line agrees, and not the single-line 0.020 and 0.035. `--no-transfer-threshold` sets none. A recorded run with no threshold reads back with none.

**What changes in a run.** Dimension 7 is scored by default for every pair the screen covers, so composites differ from every figure measured without `--redundancy`. A tumour-line hit two lines agree on can now fill Slot 3, labelled as transferred with its weight. The cell-line register is now always loaded, so tumour-line L1000 hits are weighed and, with no threshold set, listed as screen leads where they were not evaluated before. The command line no longer looks for the gene index under `tahoe_check/`; the built-in copy is the same file. A drug approved only through EMA is labelled so without `--ema`.

**Not checked.** GEO's terms for redistributing the two files. No anchor or benchmark run was re-measured.

**Reverses if:** GEO's terms forbid carrying the files, or EMA moves the report.

---

## D-090 — Structure comparison is compiled into the program; Foldseek is the cross-check

**Date:** 2026-12-17. **Decided by:** the human ("Let's build foldseek into our application"), reversing this project's rule that Foldseek is an external binary that is never reimplemented. BLASTP is unchanged.

**Decision.** Dimension 2 is computed by `dr_sources::tm_align`, a Rust implementation of TM-align (Zhang & Skolnick, NAR 2005, fast mode), and no longer needs `foldseek` on `PATH`. It was written from the published method and the reference program's constants, **not from Foldseek's source**, which is GPL-3. `foldseek::tm_score` still runs the binary and is kept only as the cross-check. (`D-091` then made it always on.)

**Two things were fitted to Foldseek's output**, by comparing numbers on real structures: its scores are reported on a distance scale 0.8 wider than the reference program's, and `alntmscore` is divided by the shorter chain's aligned span counted as last position minus first. The second is one short of the true span, so a perfect match reads slightly above 1; dimension 2 already clamps to 1.

**Measured, 2026-12-17, Foldseek 463739e, AlphaFold models in `data/benchmark/`.**

| Pairs | Agreement with Foldseek's `alntmscore` |
|---|---|
| 156 kinase-domain pairs (6 queries x 26 targets; what dimension 2 uses when both proteins have an annotated domain) | 153 within 0.001, all within 0.002, largest 0.0012 |
| 26 whole-protein pairs, CDKL5 against its family | 16 within 0.001, 23 within 0.005, two outliers of 0.041 and 0.229 |
| 40 whole-protein pairs of unrelated proteins | 18 of 37 within 0.005, median 0.006, largest 0.160; Foldseek reported no alignment for the other 3, where this gives 0.17, 0.24 and 0.33 |

`dr layer1 run cases/cdkl5_n1.yaml --structures` with the built-in comparison gives CDKL1 0.980, CDKL3 0.960, CDKL2 0.959, the figures `D-027` recorded from Foldseek.

**Why whole-protein pairs differ.** On the family pairs the scores normalised by each chain's length agree to within 0.006; what moves is the span the score is divided by, which one stray aligned residue at an end changes. That is `D-027`'s weakness of the whole-protein figure, not a different fold comparison. For unrelated proteins the alignments themselves differ, all at scores under 0.5 ("no shared fold").

**What changes in a run.** A domain-restricted dimension 2 is the same to three decimals in all but about 2% of pairs. A whole-protein one (a protein with no annotated kinase domain) can differ in the second decimal. A pair Foldseek would have dropped as "no alignment" (scored 0.0) is now scored at its low TM-score. Summaries read `TM-align ...` and provenance names `AlphaFold+TM-align`. Composites that include a whole-protein dimension 2 are not comparable with ones computed through Foldseek.

**Not verified.** No full benchmark re-run. Only kinase-family and 41 other AlphaFold models were compared; experimental structures, multi-chain files and non-kinase domain carves were not. The console was not launched. Coverage was not re-measured.

**Reproduce.** `DR_TM_STRUCTURES=<folder of *-dom.pdb> cargo test --release -p dr-sources --lib domain_pairs -- --ignored` fails if any pair differs from Foldseek by more than 0.002. `cargo run --release -p dr-sources --example tm_compare <a.pdb> <b.pdb>` prints one pair.

## D-091 — Protein structures are always compared; `--structures` is removed

**Date:** 2026-12-17. **Decided by:** the human ("Remove the `--structures` option - it is always on").

**Decision.** `dr` has no `--structures` option and the console's Evidence step no longer asks. Every new run compares structures (`InputSpec::structure_comparison`, `true` from `InputSpec::new`), staging AlphaFold models in a scratch folder (`dr-structures-*` under the system temp folder) that is removed when the run ends; the models themselves stay in the cache. There is no switch to turn it off.

**Recorded runs.** A run recorded before this reads back as it ran: `structure_comparison` false, and compared only if it named a folder (`InputSpec::compares_structures`). The console's comparison check uses that. Repeating an old run from the console makes a new run, which compares.

**What changes.** Dimension 2 is scored on every run for every pair with two AlphaFold models, so no composite matches a figure measured without it, and such a figure can no longer be reproduced from the command line. A first run on a cold cache downloads two models per paralog. Verified live: `dr layer1 run cases/cdkl5_n1.yaml` with no flag scores 26 pairs (CDKL1 0.980, CDKL3 0.960, CDKL2 0.959) and leaves no scratch folder behind.

**Not verified.** Benchmark figures under the new default, a cold-cache run's duration, the console launched, Windows.

## D-100 — A result states the answer in a sentence before it counts anything

**Date:** 2026-12-19. **Decided by:** the human, having read a real run's output: *"The results that come out of a run are not intuitive at all. There needs to be a concise 1-2 sentence human-readable statement at the top that clearly states the results without any jargon and no ai-isms. Then the data results should be shown with help buttons next to them... Things like '0 reachable, 0 delivery gap, 37 unresolved and 0 rejected' are completely unintuitive and meaningless - a human has no idea what text like this means."*

**What was wrong.** `D-086` replaced the emitted/withheld split with four lists and every renderer led with their counts. Those four words are this project's vocabulary: `reachable` is a claim about blood levels, `delivery gap` is a state nothing produces, `unresolved` is the normal outcome and reads as a failure, and `rejected` is the only one that means what it looks like. A reader was given four numbers over a population (pairings of one compound with one gene) that nobody had told them about, under four words that do not mean in English what they mean here, and then a paragraph of caveats. The information was all present and correct; **what was missing is that nothing said what the run found.** This is `D-050`'s class -- a check that ran whose outcome never reached the reader -- at the last hop, where the reader is a person rather than another function.

**What changed.** Three things, in the order a reader meets them.

1. **`OutcomeLists::plain` states the result in sentences.** It lives in `dr_core::outcome` beside `sort`, not in a renderer, so `dr` and the console say the same thing and so what it claims is tested without drawing anything. It holds no threshold and no ranking of its own: it reads the sorted records and says which case the run is in. For the pasted run it says *"No drug can be recommended for this case. The run examined 37 ways a drug might act on this disease's targets, 13 of them approved drugs, and for every single one the measurement that would settle it has never been published."* and then *"For 28 of the 37, what is missing is the same thing: how much the compound changes the target."* When something is reachable it **names the drugs** -- a count there is as useless as the four counts were -- and bounds the claim in the next sentence, because reaching a blood level is not reaching the tissue. Four states, and each is a different claim: nothing was sorted at all, something is worth trying, everything is unjudgeable, everything was ruled out. `None` for a report written before sorting, which must never be told to a reader as "nothing came through" (`D-023`).

2. **The four lists are named twice.** `OutcomeList::plain_label` and `plain_meaning` are the words a person reads -- "worth trying next", "needs more than a drug can deliver", "cannot be judged yet", "ruled out" -- and `label()` stays the stored word that reports, CSVs and the run store carry. Renaming the stored word would orphan every record already written for no gain; the two are the same four lists said twice, and a human-facing renderer uses the plain one.

3. **Every figure on a result screen has a "?".** Eight new topics: the four groups one each, plus what the groups are over, what is missing, the labels on a row, and the four-slot check. `help::Kind` is new and decides one word: a result's bullets read "How to read it" rather than "How to choose", because a reader of a finished run is not choosing anything and the old heading told them they were.

**What this does not change.** `sort` is untouched, so no record moves between lists and no figure in any report changes. Nothing is dropped from the screen: the counts, the four-slot tally, the per-row labels and every caution are all still there, below the statement rather than in front of it. The count of pairings is now printed next to the count of distinct approved drugs in the same row, which is `D-078`'s correction applied where a person reads it rather than only in the tally.

**Verified.** A jargon test asserts that no sentence `plain` or `plain_meaning` produces contains "slot", "reachable", "unresolved", "delivery gap", "rejected", "provenance", "invariant", a layer number or a decision or open-question identifier. A console test opens all eight new topics and asserts each draws its title under "How to read it" and never under "How to choose", and that each list's "?" is about that list. The existing sorted-run test now asserts the result names the drug (*"1 drug looks worth trying next: Allopurinol"*) rather than counting lists. fmt and clippy clean, 102 suites.

**Not verified.** The coverage gate. It is **failing**, at 94.91% of lines against a bar of 95%, and it was failing before this change: `D-099` took it under and nothing noticed, because the check being run was `cargo llvm-cov ... | tail -3; echo $?`, which reports `tail`'s exit code and never the gate's. This change adds covered lines and does not close that gap. How any of it looks on screen: no screenshot was taken, and the console was not launched. Whether a reader who has not seen the old output finds the new one clear -- the only test of that is a person reading it, and the wording is a first attempt, not a measured one.

**Reverses if:** a reader finds the plain sentences misleading in a case this has not been run on. The statement is built from the records and asserts nothing they do not, so the risk is emphasis rather than error -- but a sentence that says "no drug can be recommended" about a run that reached no target at all would be wrong, which is why that case has its own wording.

---

## D-099 — A run never holds its own answer: the hand-entered measurements stop being an input

**Date:** 2026-12-18. **Decided by:** the human: *"We should always run blind. I don't think it makes sense to use the desired result as input into the model."* Then, on being told that the allopurinol row is a real measurement from this project's own screen and that withholding it costs the CDKL5 anchor its emission: *"Yes, drop the evidence toggle and make it only blind."*

**What changed.** The blinded arm `D-044` built is now the only arm. There is no `--no-curated` and no console toggle, `dr_core::evidence::CuratedEvidence` and `dr_run::EvidenceArm` are deleted, `ScreenLibrary::for_run` is gone, and Engine L's hand-entered-reading branch is deleted: Slot 2 is filled by a reading verified against the article it claims to come from, by a figure reading the trust gate admitted, or not at all. A run's direct screen measurements come only from a `--screens` file a person named, or a compound-measurements source added to the data library.

**What was kept, and why.** `crates/layer2/measurements/project.yaml` still ships inside the program, and `ScreenLibrary::builtin()` and `project::shipped()` still read it. It is this project's record of what it measured -- the Rarebase allopurinol -> CDKL2 2.53-fold with its dose, timepoint and figure -- and deleting the file would lose the record rather than close the hole. What closes the hole is that nothing on a run's path reads it, and `no_run_reads_the_hand_entered_measurements.rs` is a source scan in the shape `rank_statistic_is_not_an_effect_size.rs` already uses: it covers **all six crates that depend on `dr_layer2`** -- `bench/src` included, since a readmission there would move a recall figure. Two things about that scan are worth stating rather than trusting. It is **two-sided**: it asserts the symbols really do occur in this tree (in test modules) as well as that none occurs outside one, because a scan whose patterns have gone stale passes exactly like a scan that finds nothing wrong. And its test-module exemption tracks brace depth, because `#[cfg(test)] mod test_support;` is a *declaration* with no block -- the first version read it as the start of one and so exempted the whole of `crates/layer2/src/lib.rs` from line 32 down, which is the file a readmission would most plausibly land in; the detector is now self-tested on that exact case. What it still cannot catch is a call spelled another way, such as binding `project::shipped()` and reading `.papers` off the binding. The guard against that is that the consuming code is deleted. `dr_run::library::shipped_project_measurements` still lists the file with its hash on `dr data list` and the console's Data screen, now labelled "read by no run".

`dr_rank::Arm::Curated` is also kept. Every run records `Blinded`, but a store written before today holds runs that held those measurements, and the console's history, its run comparison and `dr rank fit`'s `CuratedArm` refusal all have to read them. The history badge is inverted accordingly: a blinded run reads "retrieval only" in neutral tone and a curated one reads "HAND-ENTERED ANSWERS HELD" as a warning, because the state worth flagging is now the one that used to be normal. The run announces the withholding on stderr unconditionally rather than only when a switch asked for it -- there is no switch, and a reader who is not told cannot tell this run from one of the old ones (`D-023`).

**What it costs, measured by the tests rather than by a run.** The CDKL5 anchor's allopurinol -> CDKL2 fill and the ADSS1 anchor's metformin and imeglimin fills are all gone. `run_for_target` against the cached ADSS2 responses now reports **0** Slot 2 effects where it reported 2, with both compounds still surfaced as literature hits and the isoform left for Layer 3 -- the isoform note travelled with the hand-entered reading, so withholding the number withholds the resolution too. That is `D-044`'s `--no-curated` measurement arriving as the only measurement: **recall @1 0.0%, MRR 0.000, 100% abstention on both anchors**, which `D-070` already recorded as what the pipeline can establish on its own. The 50.0% arm no longer exists, and any figure quoted from it must now name the date and the build.

**Why this is right even though one of the three rows is sourced.** Two of the three have no source in this repository at all (`D-057`): neither ADSS2 magnitude is in any document `data/` holds or any text the pipeline can retrieve. The allopurinol row is different -- it traces to this project's own study PDF, figure and caption -- and it is still the answer the CDKL5 anchor is asked to find. A measurement that is both legitimate evidence and the thing under test cannot be an automatic input; it can be a file a person names, for a run whose purpose is to use it.

**Not verified.** No live run was made. Both anchors' and the generated set's figures under this build are unmeasured -- the claims above come from the cached-response unit test and from `D-044`'s earlier `--no-curated` arm, not from a run on 2026-12-18. The console has not been launched. Windows is unbuilt here; CI's Windows job is the check.

## D-098 — Reading a PDF is this program's job, and Poppler stops being a thing to install

**Date:** 2026-12-18. **Decided by:** the human: "pdftotext should be built into the application, not a system dependency. If it is a system dependency, then it needs to be built into the application." The same ruling as `D-090` and `D-091` made for structure comparison, applied to the other program this one shelled out to.

**What changed.** `dr_sources::pdftotext::PdfToText` no longer runs `/usr/bin/pdftotext`. It reads the PDF in process with `pdf-extract` (MIT, pure Rust over `lopdf`, no C dependency), so a release archive carries everything a free copy needs and a machine without poppler-utils reads papers instead of reporting every copy unreadable. The struct lost its `binary` field and `is_available()`; `PdfError::ToolFailed` gained the tool's name and `PdfError::Unreadable` replaces it for a PDF this program cannot parse.

**It is not the same text, and that is measured rather than assumed.** `bench/extract/pdf_text_agreement.py` against Poppler on four open-access articles, 2026-12-18: **word occurrences agreeing 0.9900-0.9973**, **word sequence agreeing 0.7118-0.8148**, and **every figure legend and table present in both**. The two figures answer different questions and the low one is not about lost text: blocks come out in a different order (an abstract after an introduction), a word broken across a line is rejoined by Poppler and not here (`dose-response` stays two tokens), and a superscript can split one (`99 th`). Nothing went missing on any of the four. Reproduce it with `cargo build --release -p dr-sources --example pdftext` and `DR_PDF_PROBE=target/release/examples/pdftext`.

**What that costs, and who it reaches.** A model is shown this text and its quote is checked against this text (`D-045`, `D-048`), so the two agree by construction. What does not carry over is a quote recorded from Poppler's output: a free copy cached before today holds Poppler's text under its own cache key and is served unchanged, so old and new readings coexist, and a quote from an old one may not be found verbatim in a re-fetched copy. Four of the four articles keep their legends, which is what the figure route reads (`D-068`); the figure route itself is unaffected, because it renders rather than extracts.

**The honest cost of building it in: a timeout no longer kills anything.** A shelled-out converter was killed and reaped, so nothing outlived the call. The parser runs on a blocking thread, a panic in it is caught as `Unreadable` -- a malformed PDF is input, not a bug here -- but `timeout` ends this call and cannot end that thread, so a parser wedged on a pathological file holds a thread until the program exits. `max_input_bytes` is what bounds that, and no third-party crate changes it.

**`pdftoppm` is still shelled out and is still a system dependency.** The figure route renders a PDF page to a PNG (`D-068`), and rendering is not text extraction: there is no mature pure-Rust rasterizer, and the alternatives are a C++ library (pdfium) or an AGPL one (MuPDF). Nothing was decided about it here. Where it is absent the figure route reports the page as unavailable, which is `D-020`'s rule working, and `PdfError::ToolMissing` now names which tool is missing so the two cannot be confused.

**Found on the way, and fixed.** The page renderer returned from a timeout relying on `kill_on_drop`, so `render` could return with the renderer still running -- the gap `D-029`'s and this module's own "nothing of it outlives the call" forbids. It now kills and waits, and drains the error stream as it is written so a flood cannot fill the pipe. A test asserts the process is gone and reaped; it failed before the fix.

**Tests stopped being skippable.** `tests/fixtures/bin/fake-pdftotext` stood in for the converter and `DR_SKIP_PDFTOTEXT` skipped the tests that wanted the real one, so on a machine without poppler the conversion was never exercised at all. Both are gone: `pdftotext::tiny_pdf` builds a real, valid, uncompressed PDF carrying given lines, and every test reads one. `fake-pdftotext` and `fake-missing-interpreter` are now unreferenced files.

**Not verified.** A scanned PDF with no text layer was tested only through a page carrying no text, not through a real scan; no benchmark or anchor run was re-measured through the new reader, so no figure in `CLAUDE.md` is restated here; the console was not launched; Windows was not run, and this removes a `/usr/bin` path that never existed there.

## D-097 — The Evidence step asks its questions and stops explaining itself

**Date:** 2026-12-18. **Decided by:** the human, on reading the step: the model's name and gold-set score, the "Your own compound measurements" card and two paragraphs about what reading the literature does were each named as confusing or not actionable.

**Removed from the step.** (a) The model's name and its gold-set score (`D-096` records the first; the score ships with this model and never moves, so the row raised a question and answered nothing). (b) The **"Your own compound measurements"** card: with an empty data library it said only "None in your data library", and nothing in it could be acted on from that step. (c) The card's lead line and badge, the paragraph naming the six indexes, and the two notes about what a reading is worth and where it happens.

**The same rule reached Scoring.** The note under the weights switch ("hand-set ... no recorded derivation (OQ-33) ... no slider") and the one beside the transfer threshold ("between 0 and 1; 0.05 counts a cancer-line result only when two lines agree") are now in `Help::Weights` and `Help::TumourLineTransfer`, where the rest of each decision already was. A test asserts each sentence is in its topic, not merely off the step.

**Where each thing went.** The six indexes, what a reading yields, where it runs, and the honest statements -- an amount counts only because the model was checked against 40 hand-read effect statements, and the disease-model route's accuracy is **not measured** -- are all in the card's "?" (`Help::PaperReading`), and a test asserts each is in that topic rather than merely gone. The one thing still said in words on the step is the case where readings will **not** count, shown only then.

**Also removed: the "Built in" card.** Its four rows -- paralog screen, EU approvals, L1000 cell lines, L1000 gene index -- are each built into the program or downloaded for the run (`D-089`), so the card asked four questions whose answer is always the same one, and offered a swap only to someone whose data library happened to hold a file in that role. **Transfer threshold** moved from that card to **Scoring**, where the other two numbers that change how candidates are scored already live. The datasets are still named, once, where a run records what it was given: `InputSpec::instead_of_a_file` now returns "the program's own copy (AbbVie 36K, Flister 2024)", "the program's own copy (GEO GSE92742)" and "EMA's report, downloaded for this run", which the Review step and the run comparison print. A file that moved is reported on the **Data** screen, which is where files are kept.

**One row survives the "Built in" card, and only in a dead end.** A run being repeated can name a file for one of those four roles, and that file can be gone -- which blocks the step, and removing the card removed the only way to say "use the built-in copy instead". So a row appears for exactly that case, with the path, a `FILE NOT FOUND` badge when it is missing, and one button that puts the run back on the program's own copy. It is a way out, not an input, so it is not shown when there is nothing to get out of.

**The two either-or choices are switches, not radio pairs** (the human's word): hand-entered measurements (use all / blind test) and weights (designed / fitted file). `widgets::toggle` draws both options' words either side of the switch, the chosen one in full strength and the other muted, because a switch alone makes the reader guess which end means what -- the same argument as a badge always carrying its word. Its `name` is the question the switch answers; that is the tooltip, the accessible name, and what a test asks for.

**What this costs.** The console can no longer tick a measurement source on or off for a run, nor substitute a library file for one of the four built-in inputs. A run is given one with `--source` on the command line, sources are added under **Data**, and a repeated run keeps the ones it was given -- the Review step lists them, so none is silent, which is what `D-023` asks.

**Not verified.** The console was not launched; the step is covered by its harness tests.

## D-096 — The console reads with the model on this computer, and offers no choice of another

**Date:** 2026-12-18. **Decided by:** the human, on seeing Claude still named in the Evidence step after restarting the app: "We no longer use claude, and we should be using the built in AI model that we just integrated. There should be no callout for specifying a model anymore."

**Why it still said Claude.** `D-094` made the local model the default *where none was chosen*, and the chosen model is saved in the console's config. A person who had picked Claude Code before that release kept it, and the Evidence step showed it. A default that only applies to new users is not a default.

**Decision.** The console reads papers with `ReaderModel::default_reader()` — the model that runs on this computer — always. The Evidence step names it and offers nothing to change it: no Model row, no "Models…" button, no account line. A **repeated** run reads with it too, whatever the recorded run used, because repeating makes a new run. Naming another reader is the command line's (`--reader`, `--reader-tool`), where its gold-set score has to be named too.

**What the Models screen is now for.** Signing in to Claude Code or the Codex CLI, scoring a model on the gold set, and choosing the model the Data screen's mapping proposals use. Its wording says so: it no longer claims to choose the model that reads, which it no longer does.

**What the step shows.** Not the model's name and not its gold-set score. The name is of no use when it cannot be changed, and the score -- how the model did on 40 effect statements a person had read by hand, which is what lets an amount it reads count as evidence -- ships with this model and never moves, so the row raised a question and answered nothing. What a reader has to know is the case where it does **not** hold, and that is now one plain sentence shown only then: "Amounts read from papers will not be used as evidence: this computer is not running the reading model the program measured." The two causes stay apart on `D-023`'s rule -- a model that cannot run here says so instead.

**What blocks a run.** Only that the model cannot run here — the program downloads llama.cpp for Linux on x86-64 only — and the message says to turn reading off or to use the command line with `--reader-tool`. The "sign in first" and "an API reader cannot read in the console" gates are gone with the choice that made them reachable.

**Not verified.** The console was not launched: the change is covered by its harness tests (the Evidence step names `local:qwen3.8-27b` and has no `Models…` button; a saved Claude Code choice no longer reaches the wizard; a repeated run's spec names the local model). The screenshot test renders the Evidence step above this card and was not read for it, and it needs a workspace with recorded runs, which this one has not.

## D-095 — What a reading, a score and a structural score are each about, after an adversarial review of PR 62

**Date:** 2026-12-18. **Decided by:** me, fixing what four independent reviews of PR 62 found. Nothing here reverses a human decision; each item is a check that claimed more than it did.

**The label checks (`D-087`) kept three readings that put a wrong figure or a wrong dose on a `reachable` record.** All three were reproduced by running the checkers.

- "One whole sentence" was two checks that disagreed. The interior-break test fired only where the next sentence began with a **capital letter**, so `... 90 mcg/mL is the maximum plasma level after 5 g.` run on from a dose sentence was kept and the record printed `after 10 mg` — the dose from the other sentence, 500 times out. And the end test accepted a quote cut at an internal full stop, so cutting at `vs` in `30 mcg/mL vs. 3 mcg/mL of oxidrugol` dropped the second level and turned the multi-level refusal into an acceptance. Both are now one comparison: the quote must be **exactly one sentence of the label, its end mark included** (`sentences`, `is_one_sentence_of`). A full stop used as an abbreviation ends a sentence by that rule, so such a label is refused rather than read across — which is what `D-087` claimed all along. The prompt now asks for the full stop.
- `stated_molecular_weight` returned a weight for a label stating two, whenever both stood in one clause: the two-weight guard only looked for the phrase twice, and the reader loop `break`s at the clause's first number. `129.16 and the hydrochloride salt 165.63` gave 129.16, which overstates a molar peak by 28% and can flip a record to `reachable`. A clause holding more than one plainly-written weight now gives `None`.
- Nothing tied the dose to the figure: `doses of 100 mg and 300 mg ... 3.3 mcg/mL` was kept with either dose. A sentence stating more than one dose is now refused, for the same reason as the multi-level rule.
- `45 ng/mL hr` was read as a 45 ng/mL peak; the AUC rule covered `·`, `*`, `x` and `/` but not a space. Whitespace followed by `h`/`hr`/`min` now continues the unit. Spelled-out time (`45 ng/mL hours after dosing`) stays a level, because that is prose about when.

**The shipped gold-set score was pinned to a file name.** The unpacked `llama-server` was never hashed — only the archive, once, at download — and the only check that a reading came from the pinned build looked at `--reader-tool`. So any llama.cpp put or linked at the program's own path read under 91.7% with no flag given, **on any computer**: `cli::find` returns that path whenever the file exists, so a hand-placed engine on macOS also filled Slot 2, which `D-094` said could not happen. `EngineSpec::server_sha256` now pins the server binary, `engine_is_the_pinned_build()` checks it once per process, and `ReadingTrust::shipped` returns `Unmeasured` without it, with a note saying why rather than a silent zero (`D-023`). `shipped_through` takes the answer as an argument so the tests need no engine. The `libggml-*` libraries beside the server are still not hashed, and the weights are still trusted after the first download by a note the program wrote itself.

**Giving up lasted longer than the run it was about.** `GIVEN_UP` is a process-wide list; `dr` is one run per process and the console is not, so one slow load — `LOAD_TIMEOUT` is 300 s, which a cold 16.6 GB read can exceed — made every later run in a console session report its pieces unread, citing a run that had ended. `ask_again()` is called when a console run starts.

**Dimension 2 can read 1.000 for two structures sharing half their length.** `tm_aligned` is normalised by the aligned span (Foldseek's `alntmscore`, which the implementation was fitted to), and the aligned span and both chain lengths were computed and then discarded: `built_in_tm_score` returned the number alone. Measured on synthetic structures: a 120-residue helix against a chain whose first 60 residues are that helix scores **1.0169 aligned, 0.5000 over each whole chain**. Since `D-091` every run scores every pair, non-kinase families included, and the only guard against `D-027`'s artifact is a `contains("kinase")` domain lookup. `TmReading` now carries `aligned`, `query_len` and `target_len`, and the summary prints them and adds "the aligned part only" under 0.8 coverage. **The score and so every composite is unchanged** — this changes what the reader is told, not what is scored. Whether dimension 2 should be normalised by the whole chain is a separate question and a human's: it would move every figure in this file.

**One non-finite coordinate hung a run for ever.** Both widening loops in the search compare distances with `<`, false for a NaN at every width, and there is no iteration cap, no timeout, and since `D-091` no switch to skip the dimension — so one bad cached model wedged every run of that case until the cache entry was deleted. `read_ca` now drops an atom whose coordinate is not finite. `alphafold::looks_like_pdb` accepts any body holding `\nATOM `, so this was reachable from a cached response.

**Three reports said "not used" for inputs every run uses.** `D-089` made the paralog screen, the EMA register and both L1000 files default without a path, and the console's Review step, its Inputs tab and the run comparison each read the path alone — so the one screen whose job is to say what a run is about to use said "Paralog screen: not used" for a run that scores dimension 7 from it, and the comparison reported **"Same optional inputs"** between a pre-`D-089` run and a current one. `InputSpec::instead_of_a_file` is now the one rule and all three read it. `equivalent_command` had the same hole in the other direction: it emitted nothing for those defaults or for a threshold of `None`, so the printed command turned them on. It now emits `--no-redundancy`, `--no-ema` and `--no-transfer-threshold`, and says in words that a run which compared no structures cannot be repeated, because `D-091` left no switch.

**A paper read from its abstract alone because PMC could not be reached was counted as a paper read**, collapsing `D-023`'s three states into "the copy says nothing". `PairReadings::full_text_unavailable` and `ExtractionFunnel::papers_whose_full_text_failed` count it apart, and `why_no_reading` names it instead of implying the literature is silent.

**Two counts had the wrong population.** `hit_count` is **Europe PMC's** total and no other index's — it is the only one of the six that returns one — and both renderers printed it as the whole search's, so `--literature-index pubmed` read "0 papers match; 312 listed". It is now printed under Europe PMC's name or not at all. And the merged list is cut to the limit after each index has returned up to it, with nothing recording the cut: `Survey::dropped_by_the_limit` now does.

**One paper could stay two rows.** "Is the same paper" is not transitive as the rows stand — a PMC row with a PMCID and no PMID shares nothing with a Crossref row carrying only a DOI — and `merge` took the first match and never rechecked the rest, so a third index returning both names folded into one row and left the other. `merge` now folds every row that matches after the merge. Related: `normal_doi` stripped four prefixes and not `https://dx.doi.org/`, so such a record was dropped before any index's count saw it.

**Two claims were narrower than they read, and are now written out.** `tm_align`'s numeric constants are the Zhang lab reference `TMalign.cpp`'s, not the 2005 paper's; "written from the published method, not from Foldseek's GPL source" is true and does not cover that, no notice for that program travels with the file, and whether one must is a person's call. And compound **selection** no longer rests on MeSH grounding — PMC's XML carries no annotations, so a piece is chosen by the two names PubTator resolved, which means a zero is partly a claim about those two spellings; identity still resolves through an accession, so invariant 7 is intact where it decides what a compound *is*.

**Not fixed, and now recorded rather than assumed.**

- The gold score is **per-row-span precision**: scoring keeps only the amount whose quote overlaps the gold row's, while a run keeps every amount in the piece, so the gate's population is narrower than the route's.
- The score was taken on a question built from PubTator text naming one gene; a run builds the piece from PMC's XML and names every target. `read::fingerprint` hashes the model, prompt, schema and settings, not that structure, so there is no staleness signal for it.
- A free port is bound, released and then given to the server, and the health check accepts any 200 there while our child is alive, so a colliding process could answer our questions.
- The weights and the `libggml-*` libraries are not re-checked after the first download.
- A killed run leaves the server up until it has been idle ten minutes; two runs downloading at once share one partial file; nothing checks for a graphics card or disk space before 16.6 GB; the first download from the real hosts has still never run end to end.
- Windows and macOS are still not run, and the console still not launched. The Windows CI job was **red on this branch** from a test using a `cfg(unix)` helper without the gate; that is fixed and the job is the check.

## D-094 — The open model on this computer is the default reader, and its score ships in the program

**Date:** 2026-12-17. **Decided by:** the human ("make sure that ai powered lit finding and review and paper reading is on by default using the open source model"). This reverses `D-093`'s "the default reader is unchanged".

**Decision.**

- **`--reader` defaults to `local:qwen3.8-27b`** (`ReaderModel::default_reader`). Reading the literature was already on by default (`D-092`), so a run with no reader flag now lists papers from six indexes and has Qwen read them on this computer. The label blood-level lookup (`D-087`) reads with it too.
- **The gold-set score ships in the program** (`crates/layer2/trust/local__qwen3.8-27b.json`, `ReadingTrust::shipped`): with no `--reader-trust`, a reader whose fingerprint matches a shipped score reads under it, and the run prints that it did. Without this the default run would read every paper and fill no Slot 2. The score is the one `D-093` measured, tied to the fingerprint, so a change of prompt, schema, weights, engine build or thinking cap makes it stale; a stale shipped score is not used, and a test fails until the gold set is scored again. No other reader gets it.
- **Console.** With no model chosen the console reads with this one, and the Evidence step's "Read the literature" starts at **use** instead of asking. This reverses `D-080`'s "every optional input is an explicit choice" for this one input.
- **`dr extract probe` honours `--reader-tool`** and, with the default reader, reads with the local model. `--figures` is Claude-only and now needs `--reader anthropic:<model>` named.

**Fixed under review, same day.**

- **The score did not cover the settings it claimed to.** A score is checked against `dr_survey::read::fingerprint`, which hashed the reader's name, the prompt and the schema and nothing else, so a changed thinking cap (512 gave a false positive, `D-093`), weights file or engine build kept the shipped score. `ReaderModel::local_settings` is now in it. The shipped file was written again by re-scoring the same 40 cached readings (`--as-of 2026-12-18`): same 12 proposals, 11 agreed, 0 false positives, new fingerprint.
- **The score is for the program's own llama.cpp build.** With the local model and `--reader-tool <another server>`, the shipped score is not used, `--reader-trust` is refused, `--write-trust` writes nothing, and readings are cached apart from the pinned build's. So on Windows and macOS, where a named server is the only route, the local model's amounts fill nothing.
- **Where the program has no engine** (not Linux x86-64, none put there by hand) the local model counts as not installed: the command line says so before the run instead of printing "papers read by", and the console chooses no model by default and says why this one cannot run.
- **A slow computer no longer waits out every piece.** After a model that did not load, or two answers in a row past the time limit, the run stops asking and each remaining piece is reported unread with that reason.
- **The label blood-level lookup ignored `--reader-tool`**; it now uses the same tool as the papers.
- **The console's "Score on the gold set" passed no engine for the local model**, so every row came back not attempted.
- A download that sends nothing for two minutes is given up on and resumed by the next run; the engine is unpacked beside its place and moved in whole.

**Not fixed.** A run killed with SIGTERM leaves the server running until it has idled for ten minutes. The unpacked engine is not hashed again after the archive is. Two runs downloading at once write the same partial file. No check for a graphics card or free disk space before the download. The label lookup has read **one** label with this model: on the CDKL5 anchor (`--no-literature`, 2026-12-18 UTC) it read allopurinol's peak and the record sorted as reachable, as it did with Claude Code on 2026-12-12. One label is not a measurement of the reader.

**What this costs.** A first default run downloads 16.6 GB. A machine without a graphics card of about 24 GB is very slow or cannot load the model, and the run then reports its pieces as unread. Figure images are not read. The shipped score is one run of 12 proposals. A score a person did not take on their own machine now gates Slot 2 for them: the weights and engine are pinned by SHA-256, the graphics card and driver are not.

**Not verified.** Anything on another machine. The first-use download from the real hosts. The console launched.

## D-093 — An open model that runs on this computer reads the literature: Qwen3.8-27B through llama.cpp

**Date:** 2026-12-17. **Decided by:** the human ("find an open source model … that we can build into this app", then "Try Qwen first", "TRye Gemma first", "Build Qwen into the app").

**Measured first, on the 40-row gold set, one run each, thinking capped at 2,048 tokens unless said, 4-bit weights, text only.**

| Reader | Attempted | Proposed | Agreed | False positives | Precision |
|---|---|---|---|---|---|
| Qwen3.8-27B | 40 | 12 | 11 | 0 | 91.7% |
| Qwen3.8-27B, thinking capped at 512 | 40 | 12 | 11 | 1 (row 9, 360-fold) | 91.7% |
| Qwen3.8-27B, thinking off | 40 | 9 | 8 | 0 | 88.9% |
| Gemma 4 31B (Google's QAT 4-bit) | 40 | 12 | 9 (+1 alternate) | 1 (row 10, 3.22-fold) | 75.0% |
| Claude Opus 5.5 through Claude Code (`D-092`) | 40 | 13 | 12 | 0 | 92.3% |

Row 24 (gold 2.0x) is read as 1.7x by all three models. With thinking uncapped Qwen wrote over 9,000 tokens on the first row and never answered. With a 16,384-token window row 15's answer was cut off; 32,768 holds it.

**Decision.**

- **`local` is a reader provider** (`Provider::Local`, `--reader local:qwen3.8-27b`). `dr_sources::local_model::QWEN_27B` holds the model: Apache-2.0, unsloth's `UD-Q4_K_M` GGUF at a pinned revision, 16.6 GB, SHA-256 in the source. Its settings (weights hash, engine build, window 32,768, thinking cap 2,048, temperature 0, seed 0) are in the request the fingerprint is made from, so changing any is a new reader with no score.
- **llama.cpp is downloaded and run, not linked in.** On first use the program downloads llama.cpp's own release `b13418` (Linux x86-64, Vulkan; SHA-256 in the source) and the weights into the models folder (`DR_MODELS_DIR`, else `~/.cache/dr-models`), checks both, starts `llama-server` on a local port, asks it over HTTP with the schema as a grammar, and stops it when the command or the console exits. Linking it in needs a C++ and GPU toolchain at build time that neither this machine nor CI has. A run that is killed leaves a server that frees the graphics card after ten idle minutes.
- **`--reader-tool` names another `llama-server`**, which is the only route on Windows and macOS: the program downloads an engine for Linux x86-64 only.
- **The default reader is unchanged.** A default that downloads 16.6 GB and needs a 24 GB graphics card is the human's to choose.
- **Gemma 4 31B is not built in:** it proposed an amount on a row the hand-read marks wrong.
- **Console.** Models offers the model with no sign-in; the wizard treats it as ready.

**Scored through the program itself, 2026-12-17 (cache date 2026-12-18 UTC), one run:** 40 attempted, 12 proposed, 11 agreed, 1 disagreed (row 24), 0 false positives, measurand 100%, **91.7%**. It clears `ReadingTrust`'s bar. About 80 s per piece, 56 minutes for the 40 rows, on an RTX 5090.

**Not built.** Showing the local model a figure's image: a figure piece is reported as not read. Reading several pieces at once. A CUDA build.

**Not verified.** A second run. A case run with this reader. The first-use download from the real hosts by the program (the files were already in place; the download code is tested against local servers). Any other graphics card, a machine without one, Windows, macOS. The label blood-level lookup and the table-mapping proposal with this reader. The console launched.

## D-092 — Paper reading and the literature survey are one step, "read the literature", over six indexes

**Date:** 2026-12-17. **Decided by:** the human ("Let's merge these two into 'Read the literature'. It should also get papers from more than just Europe PMC … Do the full merge").

**What was merged.** Two routes each found papers, fetched them and put them to a model: Engine L's sentence reader (`D-045`, `D-048`), which asked by how much a compound changed a target gene, and the survey (`D-083`, `D-084`), which asked which compounds improved a model of the disease. They had two switches, two prompts, two caches and two screens.

**Decision.**

- **One switch.** `--no-literature` turns the whole step off and `--literature` turns it back on. `--extract`, `--no-extract`, `--survey`, `--no-survey`, `--free-copies` and `--no-free-copies` are removed and rejected. `--extract-max-statements` is `--literature-max-pieces`; `--survey-dir`, `--survey-fetch` and `--survey-min-papers` are `--literature-dir`, `--literature-fetch` and `--literature-min-papers`. `dr literature` lost its own `--dir`.
- **One reader.** `dr_survey::read` holds the one prompt and schema. A piece of a paper (abstract, results text, table, figure with legend, supplementary sheet) is read once and the answer carries both `findings` (the disease-model route) and `amounts` (a compound changing the product of one of the run's target genes). Engine L selects the pieces that name its compound and gene and reads them with that reader; the survey reads the gene's own papers whole. Both ask the same question of the same piece, so the second asker is served from the cache.
- **The two result lists stay apart.** An amount becomes a Slot 2 reading only through `dr_layer2::extract::verify`, as before. A finding goes to the disease-model route, as before. Nothing converts one into the other (invariant 1).
- **Six indexes.** A paper list is the union of Europe PMC, PubMed, PMC, PubTator, Crossref and DOAJ, each paper once however many list it (`dr_survey::Index`, `--literature-index` to narrow). All six need no key. OpenAlex, Semantic Scholar and CORE need a key or an account and are not wired.
- **Reading is through a signed-in tool only.** Claude Code or the Codex CLI; `--reader-tool <PATH>` names it. An API-key reader is run as the same model through its tool, so `ANTHROPIC_API_KEY` no longer buys a run's reading or a gold-set score. `dr extract probe` and `dr extract figures` still read over the API with the old sentence and figure prompts; they fill nothing in a run.
- **Console.** The Evidence step has one card, "Read the literature". The Papers screen is removed; a paper's page on the Literature screen shows its amounts, with the agree/disagree record that screen kept.

**What this costs.** A trust score belongs to one prompt and schema. The 81.8% (API) and 91.7% (Claude Code) figures were measured on the sentence prompt, so they do not transfer: `reading_fingerprint` differs, a trust file written before this is refused with "score the gold set again", and until a reader is scored again on the 40-row gold set its amounts fill no Slot 2. **Measured 2026-12-17, one run: `claude-code:claude-opus-5-5` through the merged reader, 40 of 40 rows attempted, 13 proposed, 12 agreed, 1 disagreed (row 24: gold 2.0x, read 1.7x, needs a person), 0 false positives, measurand right on every checkable row, precision 92.3%. That clears the bar.** The trust file is not installed anywhere; it was written to session scratch. `dr extract score` now scores the merged reader: the row's piece is the readable piece of the PubTator text that holds the row's quote, and a row whose quote sits in a section no run reads is answered "no effect size" without a call.

**Other changes of behaviour.** A paper with only an abstract now counts as read in the funnel. An answer without the expected fields is an error and is not cached. A tool run is counted apart from a live fetch (`Fetcher::tool_runs`).

**Not verified.** Any reader but that one. A live case run with the step on. How many calls a default run makes. PMC's and DOAJ's listings beyond one live search for CDKL5. The benchmark. The console launched. Windows.

## D-088 — Paper reading, free copies, the survey and the label lookup are on by default

**Date:** 2026-12-16. **Decided by:** the human.

(`D-092` then made the first three one step with one switch, `--no-literature`.)

**Decision.** `dr` runs with extraction, free copies, the literature survey and the label blood-level lookup on. Each has a switch that turns it off: `--no-extract`, `--no-free-copies`, `--no-survey`, `--no-exposure`. The earlier flags are still accepted, and one given after its `--no-` form turns the route back on.

**What follows from it.**

- Every figure recorded before this date was measured with all four off. A run that is to be compared with one passes all four `--no-` switches.
- The survey and the label lookup read through a signed-in tool: `--reader`'s, or the same model through Claude Code or the Codex CLI when `--reader` is reached by API key. Where none is installed the run says so on stderr and goes on without that route.
- Extraction still reads with `--reader` as given. The default is `anthropic:claude-opus-5-5`, which needs `ANTHROPIC_API_KEY`; without the key only cached readings are served and every other sentence is reported as unread.
- A reading fills Slot 2 only with `--reader-trust` (`D-081`), and the disease-model route lists a drug only with `--survey-min-papers` (`D-084`). Neither has a default, so with neither given the two routes report what they read and change no list.
- `bench run --live` reads papers and labels for every entry. It makes no survey.
- The Evidence Console is unchanged: each of its inputs is still an explicit choice, and it makes no label lookup.
- Free copies are looked for only where papers are read.

**Not measured.** How long a default run takes and how many model calls it makes. No default run has been made.

**Reverses if:** the human says so.

---

## D-087 — A label's peak blood level at or above the tested concentration makes a record reachable, labelled as blood

**Date:** 2026-12-12. **Closes `OQ-43`.** Decided by the human.

**Decision.** Asked whether a blood level at or above the tested concentration is enough to call a drug reachable, or only a tissue level is, the human answered: "Yes, that's reachable". So `DoseBasis::ApprovedHuman` means *a dose stated on the drug's own label gives a peak blood level at or above the concentration the experiment tested*, and every record carrying it prints `BLOOD_LEVEL_ONLY`: nothing shows the drug reaches that concentration in the tissue, and the peak was read by a model whose readings are not scored.

**Why blood and not tissue.** Counted by `bench/extract/label_peak_coverage.py` over the cache on 2026-12-12 (regular expressions, so a rough estimate that can err either way, not a measurement of what the reader and its checks would keep; the pool is approved labels although approval is not required): of 903 single-ingredient approved labels, covering 368 distinct named substances, 848 have pharmacokinetics text, 180 (20%) have a sentence naming a peak beside a concentration figure, 131 (15%) of those are usable as they stand because a mass figure also needs the label to state exactly one molecular weight, and 121 (13%) mention cerebrospinal fluid, brain or muscle at all, whether or not they state a level there. These count labels, not drugs (`D-019`). Requiring a tissue level would leave nearly every record unresolved for want of a figure few labels print. Under `D-086` a weaker basis is a label on the row, not a reason to hold the row back.

**How it is built.**

- `dr_core::exposure`: a `Concentration` is one positive number and one unit from a closed list; `Concentration::parse` reads a dose only when it is exactly that, so `10 uM, 24 h` or a range is no concentration. `Exposure` is five states (`NotAssessed`, `NoTestedConcentration`, `NoPeakRead`, `NoMolecularWeight`, `Compared`), because "the run did not ask", "the label states no peak" and "the peak is below the tested concentration" are different claims and only the last is about the drug (`D-023`). Two molar figures or two mass figures compare directly; one of each needs a molecular weight. `reaches()` is true only for a comparison whose peak is at or above the tested figure.
- `dr_core::outcome::sort` is the only code that produces `ApprovedHuman` (no type prevents a deserialised or hand-built label from carrying it), and only when the comparison reaches and a label matched the compound under its own name (`D-078`); a compound no label matched has none. **Approval is not asked**, and the human confirmed it on 2026-12-12 when asked whether only approved drugs may be reachable: "All drugs (not only approved drugs) are reachable". Under `D-086` approval is a label on the row and chooses no list, so a compound that is not an approved drug can be reachable on its label's figure and says `NOT AN APPROVED DRUG` beside it. A caller that asserts it otherwise gets `Screening`. A peak below the tested concentration stays `unresolved` (exposure) and the reason prints both figures. "At or above" allows for rounding: one level written in two units (1.1 mcg/mL and 1100 ng/mL) reaches.
- `dr_sources::label_peak`: a signed-in model is shown the label's pharmacokinetics text (section 12.3, or clinical pharmacology on a label with no 12.3) and proposes a sentence, a number, a unit and a dose. `check` keeps the proposal only when all of these hold: the quote is one whole sentence of that text, verbatim, starting and ending where a sentence does (so a fragment cut to drop a figure, or two sentences run together, is refused); it says peak or maximum, names the drug, and does not say metabolite; the number and unit stand together in it as one figure, exactly once (so the dose's number, a number inside another, a unit that only occurs inside a word, a length such as `200 nm` and a unit carried on into an AUC such as `ng/mL·h` are refused); the figure is not one end of a range, a bound (`less than`, `≤`) or a spread (`±`); when the sentence states more than one level, the figure is followed by `of <the label's drug name>` and the name is not the first part of another compound's (`glucuronide`); and the dose is an amount (`300 mg`, `5 mg/kg`) standing whole in that sentence. A sentence is found by its full stops, so a label that runs a heading into its text, or abbreviates with a full stop, is refused and not misread. The model compares nothing (invariant 5). A combination label is refused. The answer is cached under the whole question and the date (invariant 4).
- The molecular weight for a mass-to-molar conversion is read from the label's own description section by a fixed phrase, with no model, and only when the label states exactly one. A label stating a salt's and a base's gives none, and so does a figure with a thousands separator, in kilodaltons or given as a range, which would otherwise read a protein's `149,000` as 149.
- `dr_layer3::exposure`: `ExposureRoute` is `Off` or `On { reader }`. `gather` fetches a label and asks the model once per compound that has a direct screen measurement at one stated concentration, and whose label is its own; every other case is a stated reason and no question. `LabelPeaks` is `NotAsked` or `Asked`, a required argument of `verify_case` (`D-028`).
- The lookup is **on by default** on `dr` (the human's ruling, 2026-12-16); `--no-exposure` turns it off. It reads through `--reader` when that names a signed-in tool (Claude Code or the Codex CLI), and otherwise through the same model on its company's tool, so the default reader `anthropic:claude-opus-5-5` reads as `claude-code:claude-opus-5-5`. Where the tool is not installed, or the reader is Gemini, which has none, the run goes on, looks nothing up and says why on stderr; every record then reads "label blood level not looked up in this run". It does not check that the tool is signed in: if it is not, every label's reason reads "the reader could not be asked". `layer3 run` and `bench run --live` read it (the benchmark's scores do not, since they read the emitted list). The console passes `Off`.

**Measured** (2026-12-12 UTC, CDKL5 anchor, default arm, lookup on with `--reader claude-code:claude-opus-5-5`, against a run of the same binary with it off on the same cache date). One label was read. Allopurinol's states "maximum plasma levels of about 3 mcg/mL of allopurinol tablets" after 300 mg; at the 136.1 g/mol that label states, that is 22.0 uM against the 10 uM the screen tested, so allopurinol → CDKL2 is **reachable**, reach 1.12, printed as not context-matched because its levels are GTEx cortex and its effect is in NGN2 neurons. The lists are 1 reachable and 36 unresolved of 37 with the flag, 0 and 37 without, and the emitted and withheld sections of the two reports are byte-identical. **This is one run and it is not a replay**: the reading is a model's answer keyed to the day, and which of openFDA's allopurinol labels comes back decides whether a weight is stated. It holds only in the default arm, since `--no-curated` withholds the screen row.

**What it does not establish.**

- **Tissue.** A blood level says nothing about brain or muscle. For a brain case that is the whole question, and the caution says so on the row.
- **That the dose is a recommended one, by a route the patient would take, in adults.** The checks tie the number to its unit, one whole sentence, a dose in that sentence and the drug's name. They cannot tell an overdose study, a child's level or an intravenous peak from an ordinary oral one. The prompt asks for the right one and nothing verifies it.
- **The reader's accuracy.** No gold set of label peaks exists, and one label has been read.
- **Free against total drug, and peak against sustained level.** A label's peak is total drug at one moment; a culture dish holds a concentration for hours.
- **Which molecule the weight is of.** A salt's label states the salt's weight while its peak is usually reported as the base. Metformin hydrochloride's label states 165.63 against 129.16 for the base, which understates a molar peak by about 22%; when the tested concentration is the one stated by mass, the same error overstates. The row prints the weight and its source.
- **Coverage.** Only a direct screen row carries both a measured amount and one stated concentration. A literature reading's condition is free text and is not parsed, so the ADSS1 anchor's metformin record cannot be compared and stays unresolved on exposure. An L1000 signature states a concentration and no amount.
- **A cached answer is keyed to today**, so a run on a later date asks again and could read a different sentence (`D-048`).
- **A level of another compound in a sentence that also names the drug**, when the sentence states one level and does not say "metabolite". And the weight reader takes the first number its phrase introduces, so an unusual phrasing can still be misread.
- `read_peak` is tested against a stand-in tool and `check` against each wrong reading above and those a second review found (2026-12-16); `gather` is tested offline for a label with no pharmacokinetics section and for an unresolved compound; its path to a kept peak is exercised only by the live run.

## D-086 — Every record is sorted into one of four outcome lists, and nothing is withheld

**2026-12-11 · Status: first step built (`dr_core::outcome`, `CandidateBuilder::outcome`, `Layer3Report.outcomes`, the lists in `dr layer3 run` and in the console's Summary and Candidates tabs). The console's history, comparison and export, the benchmark and the store still read the emitted and withheld lists. Supersedes in part invariants 1 and 7.**

The human's decisions, 2026-12-11, after comparing this pipeline with the paralog-repurposing-pipeline specification (github.com/phxpranav/paralog-repurposing-pipeline), which sorts every compound and blocks none:

1. **Label, never block.** No record is withheld. Each record the run builds lands in one of `reachable`, `delivery_gap`, `unresolved` or `rejected`, and each list has its own next step.
2. **A compound that is not an approved drug is in the lists, labelled.** It is not kept apart.
3. **A drug whose safety check failed stays in its list, flagged.** The check chooses no list.
4. **A predicted effect may place a record in `reachable`, labelled predicted.** Not built: no compound-response model is chosen or tested, and `EvidenceClass::Predicted` has no producer.
5. This pipeline stays the base; that specification is borrowed from, not implemented.

**The rule** is `dr_core::outcome::sort`, and its order is the order of what must be known first:

| Fact, in the order checked | List | Gap |
|---|---|---|
| More publications report the opposite direction (`D-062`), or a direct screen row measured the target moving against the route on a measurand Slot 2 accepts | rejected | none |
| A knowledge-graph prediction for the disease, or a pathway comparator with no measured amount | unresolved, saying which | no data |
| Nothing justifies acting on the target | unresolved | no data |
| No measured or predicted amount, or an amount that does not measure the gene's product | unresolved | no data |
| An amount, and tissue evidence that is absent, a refused tumour-line transfer, or **from a different experiment than the amount** | unresolved | context |
| An amount in the tissue, and no peak blood level from the drug's own label at or above the tested concentration (`D-087`) | unresolved | exposure |
| All of the above, and no levels, levels from a system known not to correspond, or a reference level of zero | unresolved | no data |
| All of the above, with levels | reachable, with a **reach score**: the resulting level as a fraction of the disease gene's reference level | none |

Every unresolved record names what would move it. Approval and the safety check are `OutcomeLabels`, and `OutcomeLabels::all` is the one writer both renderers print in full on every row: identity, safety, evidence class, the source's tier and citation, the measurand, the experimental condition, tissue, dose basis and the levels' context match. `cautions()` are printed apart from that line. The four-slot report is still computed and still carried; it no longer decides what a reader sees.

**What "nothing is withheld" covers, and what it does not.** Every record `verify_case` builds is sorted, a second record for a pair already listed included. These, at least, never become a record and so are not sorted, and both renderers say so (`NOT_SORTED_HERE`): a pathway comparator for a compound already emitted on a measured amount; a signature that ranks the target the wrong way without measuring an amount, or names no compound or no direction; a second tissue-route hit for a compound and cell line already listed; a screen row that measured no change, which states no direction and cannot be a `MeasuredEffect`; an amount read from a paper or a figure that moves the target against the route (`Slot2Refusal::DirectionOpposesTheRoute`), whose hit is sorted as having no amount instead of as `rejected`; knowledge-graph predictions past the audited top few; and the disease-model route (`D-084`), which keeps its own lists. **A screen row that measured the target moving against the route is sorted since 2026-12-12**: Engine S keeps it in `TargetSignatureReport::opposing_measurements`, apart from `hits`, and Layer 3 sorts it as `rejected` under `Proposal::MeasuredAgainstRoute`, a rule `sort` checks against the amount and applies only to a measurand Slot 2 accepts; the reason says whether the measurement was in the disease's tissue. It has no four-slot record. It does not count as an opposing unit in `D-062`'s majority rule, which is the human's to change; instead every other record for the same compound and target carries a caution naming how many such measurements exist. No row in `crates/layer2/measurements/project.yaml` opposes its route, so both anchors' `rejected` lists stay empty until a supplied table carries one. Closing those is work, not a decision.

**What a label does not say.** A record is `measured` whenever an amount is in hand, whatever its tier; the tier and the citation are separate labels, and an inferred amount is a caution. `EvidenceCeiling` (`D-044`) is not on the record, because the gene's class is not known where a record is sorted. An article's dose is free text and is not read, so every Engine L record is `dose basis unspecified`; `experimental dose` means only that the source stated one. A reach score is never printed without whether its levels were read in the effect's own system (`D-044`: the CDKL5 anchor's are not). A green "safety check passed" is printed with what a pass covers (`SAFETY_PASS_SCOPE`, `D-075`'s rule carried to the lists). An identity read off another product's label is a caution (`D-078`).

**Earlier decisions this touches.** `D-036` and `D-037` still govern the emitted list and the slot states the sort reads. `D-044`'s context match now qualifies the reach score. `D-067`'s refused transfer is a context gap. `D-075`'s reverse-if was keyed to emission; a drug whose own risk is disproportionate now appears in a list with a passed check, so the scope sentence is the only guard and a human still has to notice. `D-084`'s route is untouched and unsorted.

**What this overturns.** Invariant 1's "an empty slot blocks emission" and invariant 7's "only an approval may be emitted" described the gate this replaces. What they protected is now carried by labels, so **a renderer that drops a label is the defect `D-034` was**: `BRD-A32241587` in the output is acceptable only with "NOT AN APPROVED DRUG" beside it.

**What does not change.** Nothing is invented (the citation rule), a tier is never promoted (invariant 2), identities are accessions (3, 6, 7's identity half), every query is cached (4), and deterministic code sorts (5): a model that predicts an amount supplies evidence labelled as predicted and never a list or a rank.

**Two states nothing produced when this was written.** `DoseBasis::ApprovedHuman` had no source (`OQ-43`), so no record could be reachable. **`D-087` supplies one on 2026-12-12**: a label's peak blood level, under `--exposure`. `EvidenceClass::Predicted` waits on decision 4.

**Reach is a score, not a bar** (the human's decision, 2026-12-11, closing `OQ-42`). The first version put a record in `reachable` at parity with the reference level and in `delivery_gap` below it. That check is gone: reach is a number on the record, `reachable` is read highest reach first, and nothing compares it to a threshold. `delivery_gap` therefore has no producer until the ceiling of achievable effects is measured, since "needs more than any approved drug delivers" is the only gap left that is not a score.

**Not decided:** whether the reference should be scaled by residual function; the ceiling annotation; source roles; the cell-type and developmental-window resolution; and how the benchmark scores four lists.

**Reverses if:** a record's labels are found missing from an output a person acts on, or a prediction is reported without its label.

---

## D-085 — A release is a tag on main, and nothing is published that CI has not passed on that tag

**2026-12-11 · Status: built, never run (`.github/workflows/release.yml`, `packaging/`, `CHANGELOG.md`, `docs/releasing.md`). No release has been cut.**

The human's decisions, 2026-12-11: releases go through GitHub Releases; versions are semantic; each release offers Linux and Windows archives holding both `dr` and `dr-console`; the changelog is kept by hand; the first version is 0.2.0; and a pushed tag publishes with no review step.

- **One version.** `[workspace.package] version`; all twelve crates inherit it. Below 1.0.0 a breaking change to a command, a case or input file or the run store raises the middle number.
- **The tag is the release.** `vX.Y.Z`, or `vX.Y.Z-rc.N` for a pre-release. `packaging/release-notes.sh` refuses a tag whose version is not the workspace's or has no changelog section, and the workflow refuses a tag that is not a commit on `main`.
- **CI is the final check.** `ci.yml` is callable and the release workflow runs every job of it on the tagged commit before it drafts, builds or publishes.
- **Built with `--locked`,** so an archive is the dependency versions the tag names.
- **Published automatically** once the archives and `SHA256SUMS` are attached. A published release is never rebuilt; the workflow refuses.
- **A pull request says what it changes.** The `Changelog` workflow fails one that does not touch `CHANGELOG.md` unless it is labelled `skip-changelog`; Dependabot is exempt.
- **A build says which release it is.** `dr_run::VERSION` is the tag's version in a release build, so a candidate reports `0.2.0-rc.1` in `dr --version`, the console's title and every run it records.
- **The write token stays out of the build.** The build job hands it only to its upload steps, so no dependency's build script runs with it.

**Why automatic publishing is acceptable:** the repository is private and the audience is the team (`D-001`), and every gate runs before the publish step. **What it costs:** a release that passes CI and is wrong is public to the team at once, and is corrected only by a new version.

**Not decided:** code signing for Windows (the programs are unsigned and Windows warns); whether a recorded run should carry the commit as well as the version; and who may push a release tag, which today is anyone who can push (a tag ruleset on `v*` would restrict it).

**Reverses if:** a release reaches anyone outside the team, which needs a review step and signing first.

---

## D-084 — A run surveys the literature, and "tested directly in a model of the disease" is a second evidence route with its own four slots

**2026-12-09 · Status: built (`dr_core::disease_model`, `dr_run::survey`, `dr --survey layer3 run`, `dr literature score`, the console's Evidence step and Literature tab); the route emits nothing until two rules are set · No published figure moves · Amends `D-083` Decision 1 and invariant 1's scope · Opens `OQ-41`, narrows `OQ-40`**

### What was asked

The human said the survey must be part of the main application and not a separate thing, asked what adding a new evidence route would cost, and then said to incorporate it.

### Why a second route and not a slot fill

The paralog route's Slot 2 asks by how much a compound changed a **target gene**. A paper that puts a drug on a patient-derived model and reports the phenotype improved names no target and no fold change, so it cannot fill that slot without lying about what was measured (`D-043`). On the CDKL5 example paper, ivabradine and solifenacin restore calcium activity in patient-derived spheroids. That is evidence about the drug and the disease. It is not evidence about CDKL2.

### Decision 1 — a separate candidate type, reported apart

`DiseaseModelCandidate` is its own type. It is not a `Candidate`, carries no `MeasuredEffect`, and nothing converts one into the other. `Layer3Report.literature` holds the route's output. `emitted_candidates` and `withheld_candidates` are the paralog route's and are unchanged, so every benchmark metric, the abstention tally and the store's indexes read exactly what they read before. `LiteratureEvidence` is `NotRun`, `Ran` or `Failed`: a survey that could not be made says nothing about the literature (`D-023`), and never fails the run.

### Decision 2 — the route's four slots

Invariant 1 holds on this route with its own four slots, each `Unfilled { why }`, `Filled` or `Failed { why }`:

1. **Disease model.** A checked result reports an improvement in a model of this disease, in a paper that names the gene or disease in its title or abstract.
2. **Measured improvement.** The reading comes from a reader that cleared the bar (Decision 3), in at least as many independent papers as the replication rule asks (Decision 4). `Failed` when more papers report worsening than improvement (`D-062`'s majority rule).
3. **Tissue context.** A supporting result was tested in a tissue category the case names (invariant 6). Never credited to a case that names no tissue.
4. **Safety direction.** The same label check as the paralog route's Slot 4 (`run_direction_check`), with the case's own hazard keywords.

Invariant 7 is a rejection beside the slots, as on the paralog route: a name that does not resolve to an approved drug is never emitted, whatever the papers say. A result read from a figure image alone, checked against nothing, supports no slot. Once any reading is trusted, slots 1 and 3 rest on trusted readings only.

### Decision 3 — readings count only from a reader scored on a hand-read gold set, and the bar has no default

`SurveyTrust` is `Unmeasured` until `dr literature score <survey> --write-trust` scores a reader against `bench/extract/survey_gold.yaml`, and the run is given that score **and** a bar (`--survey-trust`, `--survey-bar`, `--survey-min-proposed`). A score without a bar, or a bar without a score, is refused. A score for another reader admits nothing. The gold file ships **empty**: every piece in it must be one a person read in full, and nothing in this repository may write one. A reader is scored only when it has read every gold piece.

### Decision 4 — the replication rule has no default

`Replication` is `NotSet` or `AtLeast { papers }` (`--survey-min-papers`). With none set, nothing is emitted on this route. One paper is usually one experiment in one laboratory model, so how many are enough is the team's decision (`OQ-41`).

### Decision 5 — where it runs and what a run records

`dr_run::run_case` makes the survey after the three layers when the spec asks for one: search (reusing a saved survey), fetch the first N papers PMC holds, have the chosen model read the first M when M > 0, then assess each compound named. Both entry points share it (`D-080`). The console's Evidence step asks for the survey as an explicit choice like every optional input; a run's **Literature** tab shows the route's candidates, each lead with the slot it is short of and why, names that are not drugs, and opens the papers on the Literature screen. The spec, with the survey and its rules, is recorded with the run and appears in the equivalent command. `--survey` given to a command other than `layer3 run` says on stderr that it does nothing.

### What the report always says

`WHAT_A_RESULT_IS`: a result is a model's reading of one paper, and an improvement in a model is not an improvement in a patient. `WHAT_THE_SAFETY_CHECK_COVERS`, whenever a listed drug's check passed (`D-075`).

### Measured (2026-12-09, live, one run)

`dr --survey --survey-fetch 1 --survey-min-papers 1 --ema … layer3 run cases/cdkl5_n1.yaml`: 822 papers listed, 1 fetched (PMID 33888873), 1 read (two pieces, read earlier with `dr literature read`). **Emitted on this route: 0. Leads that are approved drugs: 2, ivabradine and solifenacin**, each with slots 1, 3 and 4 filled and slot 2 unfilled for one reason: no reader has been scored. AZD1080 and crenigacestat are named and are not approved drugs. The paralog route's section of the report was not compared byte for byte with a run without `--survey`; the code path that produces it does not read the survey.

### Consequences accepted

- The project now has two kinds of emitted output. Any count of "emissions" must say which route.
- The bar and the replication rule are judgement calls the team owns. Set loosely, this route emits drugs on one laboratory result.
- Slot 4 here checks the label against the phenotype and nothing else. Ivabradine is a heart-rate drug; proportionality stays with the clinician (`D-075`).

### Amended 2026-12-10: every fetched paper is read

The human's decision. A survey had two counts, papers fetched and papers a model reads, and the second defaulted to 0, so a run could fetch papers and name no drug. The second count is removed: the model reads every paper the survey fetches.

- `SurveySpec.read_top`, `--survey-read` and the console's "Papers read by the model" are gone. `--survey-fetch` is the one count, and it is now also the number of papers put to a model, one call per piece.
- A survey needs a reader that runs as a signed-in tool. The console blocks the Evidence step until one is chosen and signed in. `dr --survey` refuses a `--reader` that is not one, and a run whose spec names none reports the survey as not made.
- A fetched paper the model did not get through is listed on the report with the number of pieces left and the first reason (`LiteratureReport.not_fully_read`). It was dropped without a word before.
- A spec recorded with `read_top` still loads; the field is ignored.
- `dr literature fetch` and `dr literature read` stay two commands. That is outside a run and was not part of the decision.

Not verified: no live run has been made since the change, so the cost of reading 20 papers by default is unmeasured.

### Amended 2026-12-10: the reader's accuracy no longer gates

The human's decision, taken over the alternatives of a fixed built-in bar (60% over at least 10 findings, as `D-081` uses) and of keeping the route to leads only. This reverses the "reader trust" half of this record.

- `SurveyTrust`, `SurveyBar`, `SurveySpec.trust_score`/`bar`, `--survey-trust`, `--survey-bar`, `--survey-min-proposed`, `dr literature score --write-trust` and the console's "Reader's precision bar" are removed.
- A drug is emitted on the disease-model route when the replication rule is set and met and the other three slots are filled. Any reader's checked reading counts. The replication rule still has no default, so a run that sets none emits nothing on this route.
- What still stands between a reading and a result: the quote or table cell must be in the paper; a finding read from an image alone supports nothing; more papers reporting harm than help fails the slot; the paper must name the gene or disease; the tissue must match; the label check must pass; the compound must be an approved drug.
- What no longer does: any measurement of how often the model reads a paper correctly. **No such measurement exists**: the gold set is empty. `WHAT_A_RESULT_IS`, printed with every result, now says so.
- `dr literature score` remains as a measurement to read. `OQ-40` stays open. `OQ-41` narrows to the replication rule.
- The console's Review step no longer shows the equivalent command; a recorded run still carries it.

**Consequence to read results by:** an emitted candidate on this route can rest on a model's misreading of one paper when the rule is set to 1. Nothing on the paralog route changes.

Not verified: no live run under the new rule; no emitted candidate on this route has been produced from real papers.

### Not built

- **Any gold piece.** So no reader is scored. Since the 2026-12-10 amendment below that no longer stops the route emitting.
- `bench run --live` does not survey. No benchmark figure includes this route.
- The evidence store keeps the section verbatim in the report and does **not** index it: `dr store compound ivabradine` does not find a lead.
- The gold file's hash is recorded on a score and not pinned, because the file is empty; pin it when it has rows, as `D-081` does.
- Dose, exposure and whether a drug reaches the tissue. Tissue context is the tissue of the model only.
- Merging two spellings of one compound before the label lookup. After it, a lead carries the label's accession.
- Marking the proposed-screen shortlist with drugs a paper already tested. The Candidates tab does say which of its compounds the survey also names.

**Reverses if:** a scored reader's precision on a real gold set is too low to set any bar, or the team decides a model result alone should never be emitted.

---

## D-083 — A literature survey reads a paper's text, tables, figures and supplementary tables, and fills nothing

**2026-12-09 · Status: built (`crates/survey`, `dr literature`, the console's Literature screen); readings unscored · No published figure moves · Opens `OQ-40`**

### What was asked

The human asked for a more thorough literature search that reads figures and tables as well as text, with results in an overview table where clicking an item opens a page with more information. The example was PMC8531162 (PMID 33888873), a CDKL5 paper whose 1,112-compound screen is in a supplementary spreadsheet.

### What was missing

- Engine L asks PubTator for typed relations to one target. It finds no paper that names no relation, and reads no table.
- BioC full text carries a paper's body and captions. It carries no supplementary file. In the example paper every compound result is in a supplementary workbook or a figure.
- Nothing showed a person what the literature on a gene holds, paper by paper.

### Decision 1 — a survey is for reading and reaches no run

**Amended by `D-084`:** a run may now make a survey, and a scored reader's findings can fill the disease-model route's slots. The paralog route's four slots still read nothing from a survey.

A survey is a list of papers on a gene and what each reports. **Nothing in it fills a slot, enters a score or is read by a run.** A finding carries no `Provenance`, no accession and no `MeasuredEffect`, so there is nothing a scorer could consume (invariant 5). A compound is the name the paper writes, never resolved to a drug (invariant 7). Turning a finding into evidence would need its own decision and a gold set.

### Decision 2 — search by every name, at Europe PMC

`Topic` holds the gene's names from one HGNC record (approved symbol, earlier symbols, aliases, approved name; `D-049`) and an optional disease name. The query is `TITLE_ABS:(…)` by default. `--anywhere` searches body text too. Each row records where the paper names the topic, whether PMC holds it, and whether it is open access. Searching again keeps what was fetched before.

### Decision 3 — files come from PMC's open-access store

PMC's web pages and Europe PMC's file links refuse programs. `https://pmc-oa-opendata.s3.amazonaws.com` serves each open-access article as a folder: JATS XML, a metadata record (licence, retraction flag, author-manuscript flag), figure images and supplementary files. `dr_sources::pmc_oa` reads it and `dr_sources::article` parses the XML into passages, tables (spans expanded), figures and supplementary links. Files are cached with their SHA-256 under the query date (invariant 4).

A paper becomes **pieces**: abstract, results text, each table, each figure image with its legend, each supplementary sheet. A sheet's header is the first row that fills at least half the sheet's width; rows above it are kept as a note. 2,000 rows are kept per sheet.

A paper is never dropped silently. `Package` says whether the store held it, the record had no PMC copy, the store lacks it, or the fetch failed. `files_not_read` lists each file not read with its reason.

### Decision 4 — a signed-in model reads each piece, and code checks it

One question per piece, through Claude Code with the person's own sign-in (`D-081`). A figure's image is sent with its legend. The model returns interventions with system, readout, effect and where it read each. `read::check` keeps a finding only where the piece bears it out:

- Text: the quote is verbatim in the text shown and the text names the intervention.
- Table: the quoted cell is exactly a cell of a row shown. **The value is taken from the table's own result columns, never from the model.** The model names the compound column and result columns; each is kept only if the table has it.
- Figure: a quote must be verbatim in the legend. A finding with no quote is kept as `ImageOnly` and labelled as read from the image and checked against nothing.

Dropped items are listed with the reason. The model is shown 40 rows of a table. For a longer one it names the columns and lists no row; the first version listed rows and reformatted their values, and all 40 were dropped.

### Decision 5 — the overview and the page

`dr literature search|list|fetch|read|show|compounds`, each with CSV and JSON. `read` prints what would be sent and sends nothing without `--send`. The console's **Literature** screen has the overview table (filter, order, fetch the next 20), a compounds tab, and a page per paper: files, every piece (text, sortable table, figure image), findings with what each was checked against, dropped items, and files not read.

### Measured on the example paper (2026-12-09, live)

- CDKL5 with "CDKL5 deficiency disorder": 822 papers listed.
- PMID 33888873: store version 2, CC BY, full text, 0 tables in the article, 5 figures, 21 supplementary sheets, 6 files not read (one Word file, five PDFs).
- Claude Code (`claude-opus-5-5`) on four pieces. Results text: 10 findings, 0 dropped, naming ivabradine, solifenacin, AZD1080 and crenigacestat. Fig. 5: 5 findings, 0 dropped. Table S7: compound column `Product Name`, 1,112 names, eight result columns. Table S8: 15 names, no result.

One run on one date. No finding was checked by a person.

### Not built

- **Any score for the readings (`OQ-40`).** There is no gold set of pieces. A kept finding passed the checks above and nothing else.
- PDF and Word supplementary files. They are listed as not read.
- Papers outside PMC's open-access store: abstract only.
- Codex and the API readers for a survey. Codex refuses an image.
- Resolving a compound name to a drug, or merging two spellings.
- Reading more than 40 rows of a table. The page shows and sorts all kept rows.

**Reverses if:** PMC closes the store to anonymous reads, or a gold set shows readings too unreliable to show.

---

## D-082 — A run's data is a library of files known by their contents, and a user's own table is read through a mapping

**2026-11-22 · Status: built for known formats, user compound screens and the console; a model's draft mapping built and unscored, a proposal for a new role not built (`OQ-39`) · Supersedes `D-080`'s "every path resolves from the workspace" for data files · No published figure moves**

### What was asked

The human said the data and directory setup of a run was specific to the cases tested and assumed too much: a user may have some, none or different data. They asked for a model that presumes no directory structure, lets the user give the data they have, and lets them give data the software has not seen, to be reviewed and integrated by an agent. They approved the plan with four choices: a user-supplied measurement may fill Slot 2 on one person's approval, labelled and on trial; an agent sees a profile and sample rows, or names and types only when the file may hold patient information; the library is per user; files are referenced in place by hash.

### What was wrong

- `InputSpec` had one named path field per known file, so a new kind of file meant changing the struct, the command line, the wizard and the store.
- The console looked for the EMA report, the paralog screen and the L1000 tables at fixed paths under the workspace, and read the gold set from a checkout path.
- The paralog screen's format was chosen by file extension: `.tsv` was Flister, anything else Dede.
- The L1000 gene index was looked for at `tahoe_check/…` under the working directory. When it was absent the run used an empty index and said nothing (`D-028`'s shape).
- The only direct measurements a run could read were compiled into the program. Any screen entry without a PMID was cited to "Rarebase" with a fixed date.
- A run recorded the path it was given, so an edited file left the record unchanged.

### Decision 1 — a run is given sources, each known by role and contents

`InputSpec.sources` replaces the four path fields. A `SourceRef` has a `Role` and a path, and once the run has loaded it, the SHA-256 of its bytes and the `Format` its contents were recognised as. `Role` is a closed list (paralog screen, non-US approvals, cell-line register, L1000 gene index, compound measurements, weights), because each feeds one typed input. The format is read from the file's header and never from its name. `Resolved::load` refuses a file given in the wrong role, a second file in a role that takes one, and a file whose contents differ from a hash the spec states: running with a changed file is a new run, not a repeat. Runs recorded with the old fields read back as sources with no hash, which is what they recorded (`D-023`). The comparison checks sources by hash where both runs have one.

Layer 2 takes its gene index and screens as one required `Layer2Inputs` argument. With no gene index the run says every target is treated as not measured by L1000. The command line still uses the `tahoe_check/` copy when it is there and no flag names another, so reproduced figures do not move; the console has no such fallback.

### Decision 2 — a table in a layout of its own is read through a mapping

`dr_run::table` reads a delimited file or a workbook sheet, profiles its columns, and applies a `Mapping` that names the compound, gene and effect columns and states what the file does not: measurand, cell model, tissues, dose, time and citation. The rules that keep invariant 5 and `D-033`:

- A mapping points at columns and cannot compute. Each entry's accession carries the file's hash and row number.
- The effect is a fold change or its log2. There is no entry for a z-score, rank, p-value or enrichment score.
- The measurand is never assumed. "Not stated" is allowed and such rows cannot fill Slot 2 (`D-043`). Levels are `NotAvailable`.
- A gene named by symbol carries no accession. It reaches a target only through that target's own resolved symbols (invariant 3). Compounds resolve later like any other (invariant 7).
- Every row that cannot be read is listed with its reason, and a mapping that reads nothing is refused.
- An entry is cited to the name the person gave the source, with the date it was added.

### Decision 3 — the library is per user and points at files where they are

`DataLibrary` is one JSON file in the user's data folder, shared by `dr data` and the console. An entry holds a path and a hash and is `Known`, `Mapped` or `Held`. It reports `Missing` or `Changed` when the file is not as added, and a moved file is relinked only if its contents match. A mapped entry starts **on trial**, and a run records which of its sources were on trial. A file no role fits is `Held`: listed, and read by no run. Removing an entry never deletes the file.

### Decision 4 — the console

A **Data** screen lists the library, adds a file by its contents, and walks an unseen table through profile, mapping, check and add. The wizard's optional inputs offer the library's files and assume no path. The L1000 gene index is an explicit choice. A person's own measurement sources are ticked per run and are read in both arms: the blind test withholds the project's own measurements, not the user's. The gold set ships inside the program, so a project folder can be any local folder.

### Not built, and not verified

- **Agent review of an unseen table is built since 2026-11-23 for the mapping, and not for new roles** (`OQ-39`). `dr_run::review` shows a signed-in tool (Claude Code or the Codex CLI) the table's profile and its first 20 rows, or column names, types and counts only, and never the file's name. `check` keeps a column only if the table has it and a statement about the experiment only if the text it rests on is, character for character, in what the model was shown; everything else is listed as not kept. A column the model calls a statistic is not taken as the fold change (`D-033`). The result fills the console's form, or `dr data propose` prints it as a draft `Mapping` that `data check` refuses until a person completes it. The person sees the exact message before it is sent, the mapping records `proposed_by: model`, the entry is on trial, and the rows are read by `table::apply`, which the model never touches (invariant 5). The answer is not cached: it is a draft, and no run reads it. **Not scored**: there is no gold set of tables, so nothing says how often a proposal is right; the check confirms that the text a statement rests on is in the table, not that the text supports the statement, so the basis is printed beside each one for the person to judge, and the person's check of the read rows is the control. **Tried once for real**: Claude Code (`claude-haiku-5-5`) on a seven-column synthetic table, both sharing modes, named every column correctly and refused the z-score column; its first answers wrote explanations where verbatim text was required and all four experiment fields were dropped, which the prompt now addresses. One table is an anecdote. The Codex CLI route has never been run.
- **The project's own measurements ship as a file since 2026-11-23**: `crates/layer2/measurements/project.yaml`, embedded in the program and read by `dr_layer2::project`. `dr data list` and the Data screen show it with its hash. The values are unchanged and a test pins each one; `EvidenceArm` still decides whether a run holds them. A user cannot replace or extend that file.
- **Hand-read paper results from a user** have no route in. Only screen-style tables do.
- **`txgnn/` outputs** are still looked for under the run's root (`Layer2Inputs::kg_root`).
- **No public file is downloaded for the user**, and no folder is scanned.
- **Measured:** both anchor reports are byte-identical to `evidence-console`'s on one cache (UTC 2026-11-22), with `--redundancy` and `--ema` and without `--structures`.
- **Measured 2026-11-23, one cache (UTC 2026-11-23):** the CDKL5 anchor run blind emits 0 of 37; run blind with a two-row mapped table holding the project's own allopurinol and CDKL2 value it emits 1, withheld 36, with Slots 2 and 3 cited to `file:<sha8>:row2`. Target, target justification, tissue basis and safety are identical to the curated arm's emission; `Levels` is `not_available` because a table states a ratio and no baseline. Every measurement from a source on trial carries `[supplied by the user; on trial]` in its citation (`dr_run::inputs::ON_TRIAL_MARK`), so the emitted candidate says it and not only the run's record; that label was missing until this run showed it.
- **Not verified:** the generated benchmark was not re-run. The Data screen has been driven only through the test harness and has not been looked at on screen. Windows is unbuilt for this change.
- **Adversarial review, 2026-11-25 (PR #49): what it found and what changed.** Three independent reviews of the diff found no blocker and these defects, all fixed. (a) A user's file in the screen-library YAML layout was not on trial, and an entry in it naming no source was cited to the Rarebase screen. Every compound-measurements file a run is given is now on trial until a person clears it, an entry naming no source is cited to the file, and a PMID such a file states is quoted in the citation and is not the citation, because nobody here has read that paper. (b) Rows of one file opposing the route were dropped and the agreeing rows each counted as independent support. Rows for one compound and gene that disagree in direction are now all left out with a note, and the majority rule counts one support per source and names it. (c) `file:<hash>:rowN` counted rows after blank and comment lines were removed; it now names the file's own row. (d) The basis check accepted the software's own wording around the table ("text", "rows"); a basis must now be a column name or a shown cell, and with names only a stated value must itself be written in a column name. (e) A proposed effect column must hold numbers, and one column cannot be two things, on the model path and in `table::apply`. (f) `dr data propose` sent without a preview; it now prints the message and sends only with `--send`. (g) Names-only sharing of a file with no header row would have sent its first data row; it is refused. (h) Every workbook was taken for the EMA report, so a workbook table could not be profiled or mapped. (i) The console and `dr data` saved over each other's library changes; a save over a file changed elsewhere is refused and the console re-reads. (j) "Add as it is now" discarded a mapped entry's mapping. (k) The equivalent command dropped a mapped source's mapping; it names the library entry. (l) A symbol row matched a target ignoring case, so mouse `Cdkl2` matched human CDKL2; the match is exact.
- **Known and not fixed.** A person who declares a z-score column to be a log2 fold change is believed: nothing in a column of numbers says which statistic it is, and a rule on the column's name would be the keyword list invariant 6 bans. What stands against it is that the file is on trial and says so on every candidate (`D-033` holds on the model path and by declaration on the person's). `padj` is carried and not gated, which is `OQ-27`. A row naming its gene by NCBI id matches only a target whose accession is an NCBI id. One file has one library entry, so a second mapping of the same table replaces the first. Slot 3 for a mapped row rests on the tissues the mapping states, cited to the row. The Codex CLI route runs in a read-only sandbox that can still read the user's files, and has never been run. Hashing and parsing large files happens on the console's drawing thread.

---

## D-081 — A chosen model reads papers, and its readings fill Slot 2 only once the gold set has measured it

**2026-11-21 · Status: built; Claude Opus 5.5 measured over the API (from cached readings) and through Claude Code (all 40 rows); Codex, OpenAI and Gemini never called · Supersedes `D-080` Decision 3's "paid extraction stays on the command line" · No published figure moves**

### What was asked

The human asked to sign in to a Claude, Gemini or ChatGPT account from the console and choose the model that reads and parses papers. They chose: a model's readings fill Slot 2 only once it has been scored on the gold set; and the console offers reading inside a run, a screen for reviewing one paper, and scoring a model on the gold set. They then asked that signing in go through each AI's own command-line tool and a browser login, not an API key, and chose Claude Code and the Codex CLI.

### Decision 1 — the console signs in through Claude Code or the Codex CLI

The console reads through each provider's own command-line tool, signed in to the person's account: Claude Code (`claude`) for a Claude account, the Codex CLI (`codex`) for a ChatGPT account. **Sign in** runs the tool's own login (`claude auth login --claudeai`, `codex login`), which opens a browser. The console then asks the tool whether it is signed in (`claude auth status --json`, `codex login status`) until it is. It never sees a password, token or key, and keeps only the plan the tool names, never the account's email. **Sign out** runs the tool's logout, which signs that tool out on the whole computer, and the button says so. When no browser opens, the screen gives the terminal command.

A reading runs the tool once, in an empty folder, with no tools and no saved session. Claude Code also runs with `--setting-sources ""` and `--strict-mcp-config`. Codex is not isolated that way: by its documentation it still reads `~/.codex/config.toml` and `~/.codex/AGENTS.md`, so a machine's reasoning-effort setting can change its answer under the same fingerprint (unverified; Codex is not installed here). The system prompt and schema are the same as every other reader's, and the prompt is passed as a file, because an npm install on Windows is `claude.cmd` and Rust refuses a batch-file argument containing a newline. **Every tool run and every sign-in check has the API-key variables removed from its environment** (`ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `OPENAI_API_KEY`, `CODEX_API_KEY`): Claude Code in `-p` mode uses an exported `ANTHROPIC_API_KEY` ahead of the account, so a key exported for the command line would otherwise move the console's readings onto it while the screen said "signed in". A status that reports an API key reads as signed out. A tool run counts as live traffic, and a failed or missing tool as a failed request, so a run that read through a tool is not recorded as a replay (`D-032`). Claude Code returns `structured_output` against `--json-schema`; Codex writes its final message to a file under `--output-schema`. A failed run is never cached.

Gemini is left out. Since 18 June 2026 the Gemini CLI no longer serves personal Google accounts, has no non-interactive login, and cannot constrain its answer to a schema. The command line keeps API keys for scripted use: it reads `ANTHROPIC_API_KEY`, `OPENAI_API_KEY` or `GEMINI_API_KEY`, only the chosen reader's, and sends it only to that provider. The console no longer takes API keys.

### Decision 2 — one task, three wire formats (`dr_sources::reader`)

Every provider gets the same system prompt, the same passage and candidate pair, and a reply constrained to the same schema, returned as the same `RawProposal`. So `verify` checks every model's answer the same way and the gold set scores every model on the same rows. `--reader provider:model` chooses it on the command line and defaults to `anthropic:claude-opus-5-5`; `claude-code:<model>` and `codex:<model>` read through the tools. Choosing that model sends the request byte for byte as before, so every reading already cached is still found. Readings cache per provider, and a Gemini request's cache key includes its model, which Gemini names in the URL rather than the body. OpenAI requests set `store: false`. Each key travels in a header, never in a URL, because a failed request's URL is kept in the run's traffic record. The figure reader stays Claude-only: with another reader, figures are not read, and `--figures` with another reader is refused.

### Decision 3 — a reading fills Slot 2 only from a measured reader

`dr_layer2::extract::ReadingTrust` is `Unmeasured` or `Measured(ReadingTrustScore)`, and is a required part of `ExtractionRoute::On` (`D-028`). A verified reading fills Slot 2 only when the score:

- covers every gold row, since a score over part of the set is not written;
- has no proposal on a row a person judged unusable;
- has at least 10 proposals;
- reaches **60% precision as a true reading of the article**, counting a hand-verified alternate (`D-045`).

The human chose the 60% bar and the true-reading figure over the strict one. Strict, Claude itself would not pass at 54.5%. The minimum of 10 proposals is this record's addition: without it, a reader that proposes two rows and gets both right clears the bar on two rows. Every other reading is still read, verified and counted (`readings_not_admitted`), and the funnel says why none fills Slot 2.

Two more bars hold for every score. **It must be over `bench/extract/effect_size_gold.yaml` itself**: `GOLD_SET_SHA256` pins that file's hash (CRLF read as LF, so a Windows checkout matches), and a score over a subset, an edited copy or a stale workspace copy is neither written nor admitted. Before this, a 35-row copy with the five rows a reader got wrong removed produced a trust file that admitted it. **And no agreed proposal may name the wrong measurand** where the gold set knows the right one: a right number on the wrong measurand is a wrong Slot 2 fill (`D-043`), so it refuses like a false positive and is not counted as right in the precision. The field is required, so a trust file written before it does not parse; both files in the workspace were re-scored from cache and each has 0.

A score is tied to the reader's **fingerprint**: provider, model, prompt, schema and settings. A score for another reader, or one taken under an earlier prompt, is refused rather than treated as no score. The fingerprint does not include a command-line tool's version, and Claude Code updates itself, so a score survives a change to the tool's own framing. A trust file is a local file, and the gate guards against mistakes, not against someone editing it. `dr extract score --write-trust` writes one. `--reader-trust` loads one, and so does the console, from `.dr-console/reader-trust/`.

**This changes the command line's `--extract`**, which before this filled Slot 2 from any verified reading. Without a trust file a run now reports its readings and fills nothing from them. No figure in this repository moves, because extraction is off in all of them.

### Decision 4 — the console's three screens

- **Models** shows whether each tool is installed and signed in, signs in and out through it, takes the model's full name (offered for Claude Code; an alias such as `opus` is not offered, because a score belongs to one model and an alias can move), records the chosen reader in the config, shows its gold-set score, and scores it on the workspace's gold set. The screen states how many model calls that may take.
- **The wizard's evidence step** has paper reading as one more optional input that needs a choice. With it on, the run needs the reader signed in and a usable score file if one exists, and the review step and equivalent command show the reader. The spec records the reader, its trust file, **the score loaded from that file** (the file is rewritten by every re-score, so its path alone does not say what a run read under) and the cap per paper. A run recorded before this records no cap, and reads back as not recorded, never as 3 (`D-023`). Comparing two runs that both read papers checks the reader, the cap and the score, and a repeat says when the current score differs from the one the repeated run read under. Free copies and figures stay on the command line.
- **Papers** opens a PMID, or one of the papers the inspected run cites, and lists its candidate statements: every chemical and gene mentioned together in a magnitude-bearing sentence. That is wider than Engine L's selection, which keeps only sentences about one candidate pair, and a review sends the mentions' own text, so a review's request is not one a run sends and does not share its cache entry. Any statement can be put to the reader, and the answer goes through `verify` as in a run. A person can record agree or disagree with a note, which is appended to `.dr-console/reviews/readings.jsonl`. **A review fills no slot and changes no run.** Turning reviews into evidence, or into gold-set rows, would need its own decision.

### What was measured

**Claude Opus 5.5 through Claude Code clears the gate.** Scored from the console on all 40 rows: 12 proposed (8 agreed, 3 on an alternate, 1 disagreed), 0 false positives, 0 wrong measurands, **91.7% true-reading precision**. Re-scored from those cached readings by `dr --reader claude-code:claude-opus-5-5 extract score --as-of 2026-11-21 --write-trust`, with no tool on `PATH`, it reproduced the same figures. It is a different reader from the API's, with its own fingerprint, so the two scores are two measurements, one run each.

**Claude Opus 5.5 over the API clears the gate without a new model call.** `dr extract score --as-of 2026-11-06 --write-trust` re-scored the 40 readings cached on 2026-11-06 at no cost. It reproduced `D-053` exactly: 40 attempted, 11 proposed (6 agreed, 3 on an alternate, 2 disagreed), 0 false positives, 54.5% strict and 81.8% true-reading precision. The resulting file names `readings_from: 2026-11-06`.

### Not verified

- **The Codex CLI has never been run here**: it is not installed on this machine. Its flags follow its published reference, and it is tested against a stand-in script.
- **The console's browser login has not been run.** Started without a terminal, `claude auth login` printed nothing within ten seconds, so whether its browser flow completes when started from the app is unconfirmed; the screen gives the terminal command as a fallback. Status, login, logout and reading are tested against stand-in scripts.
- **No OpenAI or Gemini API request has been sent.** Both request and response shapes follow each provider's API reference as read on 2026-11-21, and their parsers are tested against documented shapes, not against a response either API sent (`D-038`). Unconfirmed in those docs: OpenAI's usage field names, and whether Gemini's `generateContent` accepts the `x-goog-api-key` header and `responseJsonSchema` for this schema. Neither provider has been scored, so both fill nothing until someone with a key scores them.
- **Listing models was tested against canned lists only.** No provider's real model list has been read.
- **On Windows**, finding `claude.exe` or `claude.cmd` on `PATH`, and passing the prompt as a file to `claude.cmd`, are built and untested; the Windows CI job does not run the `dr-sources` tests. A timeout kills `cmd.exe` and not the tool under it.
- **Known gaps left open:** under `--as-of`, a reading missing from that date is read live and the trust file still names the `--as-of` date; signing out blocks the window until the tool returns; a sign-in is not re-checked when it expires, so readings then fail rather than the run being refused.

**Reverses if:** the human sets a different bar, or decides that reviewed readings should count. Each is a change to `ReadingTrust` or a new evidence tier, not to the screen.

---

## D-080 — A desktop console that runs a case through the command line's own wiring

**2026-11-20 · Status: built; verified on Linux by real runs on a warm cache; on Windows it builds and passes its tests in CI (PR #47) and has not been launched · `D-079` is taken by the open `screens-input-and-pathway-shortlist` branch · No published figure moves**

### What was asked, and the scope it sits in

The human asked for a Rust-native desktop app, opened from a desktop icon and working on Windows, styled after their Halyard project, that walks a run through the pipeline one step at a time and keeps every past run inspectable in a panel on the left. `D-001` scopes this project to an internal research tool with "no hosted UI" and no patient-facing output. A local desktop app for the research team stays inside that: it opens no network port, sends nothing anywhere the command line does not, and shows nothing to a family. It goes past `D-001`'s "CLI and notebook-equivalent is sufficient", and it does so because it was asked for. If it is ever opened by anyone outside the team, `OQ-32` (who may read a stored run) has to be decided first.

### Decision 1 — one wiring for both entry points (`crates/run`)

`D-028` happened because a second entry point resolved its inputs with its own defaults, and `--structures` and `--redundancy` were parsed and then dropped by three commands. A desktop app is a second entry point. So the input loaders moved out of `crates/cli/src/main.rs` into `dr-run`, which both binaries call: an `InputSpec` says what a run is given (every optional input an `Option` of a path), `Resolved::load` turns it into the states that say what was loaded (`EmaLookup::NotConfigured`, `CellLines::NotLoaded`, `TransferPolicy::NotSet`), `run_case` runs it, and `Recording` writes it to the store. `dr layer3 run` now goes through `run_case` too. Layer 3 gained `run_live_case_reporting`, which announces its two stages; `run_live_case` is that function with a callback that does nothing, so a caller showing progress cannot run a different pipeline from one that does not. The source-level guard in `crates/layer2/tests/layer1_inputs_are_threaded.rs` now scans `run` and `console` as well as `layer2` and `layer3`.

### Decision 2 — the store records what a run was given (schema 3)

Schema 3 adds three nullable columns: the run's `InputSpec` as JSON, its request counts (cached, live, absent, failed), and each case's Layer 1 report. A schema 2 store is migrated in place, because the new columns are new facts and nothing is inferred from old ones; its runs read back with all three **not recorded**, never as "no inputs" or "nothing failed" (`D-023`). Version 1 is still refused, for its original reason. Without the inputs, "run again with these inputs" could only be done by parsing a command line; without the counts, whether a comparison is clean (`D-032`) could not be checked at all. `dr layer3 run` records all three; `bench run --live` records the inputs and the counts and no Layer 1 report. The extraction route's own settings (`--free-copies`, `--figures`, `--figure-trust`, `--extract-max-statements`) are not recorded; `extract` says only whether it was on. **The migration is one-way:** once a schema 3 binary opens a store, a schema 2 binary (`main` before this) refuses it.

### Decision 3 — no silent defaults, and paid extraction stays on the command line (the extraction half superseded by `D-081`)

Every optional input in the wizard's evidence step starts unchosen, and Next stays disabled until each one is either used or explicitly skipped. Each row states what skipping it costs. A tool the machine lacks (Foldseek on Windows) can only be skipped, and is shown as unavailable rather than left unscored. The hand-entered measurements default to **used**, labelled "Use all evidence we hold". Hiding them is offered as a "blind test" and named for what it checks, which is the situation for a new case that has no screen. The paid model-extraction route (`--extract`) is not offered. It needs a credential and costs money per run, and the console says so and points to the command line.

### Decision 4 — paths resolve from a workspace, never the current directory

The command line's cache default is `./.dr-cache`. A desktop shortcut starts the app in its own folder, so it would have created an empty cache there and quietly re-fetched everything live, which reads as slow rather than broken. Step 1 asks for a workspace folder and resolves every path from it. The path is stored absolute, so a later launch from another folder finds it. It refuses a network path, and a folder inside OneDrive, Dropbox, Google Drive or iCloud by path and folder name, where SQLite file locking can corrupt the store. A network share or sync client mounted as a drive letter (Google Drive's `G:`) is not detected, and the screen says so.

### Decision 5 — patient detail is masked, kept out of the repository, and declared before export

The CDKL5 case is a real patient. The case step and the inspector's Raw tab mask the variant, sex, age at onset, HPO terms, treatments and medications until asked. The disease, gene and tissues are shown, since every screen is about them. A case typed into the wizard is saved to `<workspace>/.dr-console/cases/`, never to the committed `cases/`, and `.dr-console/` is gitignored. A different case already saved under the same id is refused, not overwritten. Export writes a CSV of candidate rows only, and the dialog before it says exactly that: no case field, the case id in the file name, and targets that imply the diagnosis.

### Decision 6 — runs go side by side

Starting a run never waits for, replaces or cancels another. The wizard keeps every run it started apart from its setup steps, so a second case can be set up and started while the first is going. Each run in progress has its own row in the history panel, and clicking a row shows its progress. A run that ends while something else is on screen is read anyway: it goes into the history, and a notice says whether it finished or failed. The workspace step stays locked while any run is going, because a run records to the workspace it began in. Each run has its own fetcher, so its request counts are its own.

Two shared resources had to be made safe for this. **The cache now writes each response to a temporary file and renames it into place.** `Cache::get` serves a truncated file as a hit, and an empty one as a hit with no body. Two runs of one case on one day fetch the same queries, so a reader could see the other run's half-written file. A test races four writers against a reader and fails against a direct write. **A new evidence store's schema is created on the UI thread before a run's worker starts**, so two workers never both find no schema and both try to create it. SQLite's busy timeout covers concurrent writes to an existing store. Running side by side also sends more requests at once to the same hosts; `D-029`'s retries absorb a `429`, and how far that holds was not measured.

### Look

Halyard's design tokens (`kitefold-labs/halyard/design/halyard-design/tokens.json`) are transcribed into `crates/console/src/theme.rs` with a test pinning the values. The theme is dark by default with a light alternative; the cyan accent darkens to its AA-safe value on light. Badges are mono pills that always carry a text label. The fonts are Halyard's bundled Space Grotesk and JetBrains Mono (SIL OFL), decoded from its WOFF2 files. **Each of Halyard's "400/500/600" files turned out to be one identical variable font**, so egui would have drawn every weight at the font's default (Light). The weights are set on the `wght` axis instead, which egui 0.37 supports. The Latin subset has no "→" or "●", so the UI writes "ALLOPURINOL on CDKL2" and masks with "•••".

### What was measured

All on cache date 2026-11-20 (UTC), from a workspace whose cache held that day's responses, with the paralog screen and the EMA register loaded:

- **A curated CDKL5 run through the console's runner replayed entirely: 477 requests, 477 cached, 0 live, 0 failed.** It emitted `ALLOPURINOL` for CDKL2, and was recorded with its inputs, its counts and its Layer 1 report. The history and the inspector read it back.
- **The blind test of the same case: 475 cached, 0 failed, nothing emitted, two screens proposed.** The comparison view calls the pair a clean comparison (same cache date, both finished, nothing failed, same case), with only the evidence arm differing and `ALLOPURINOL on CDKL2` only in the curated run. Withheld records 33 vs 34, proposed screens 1 vs 2.
- **The inspector's Layer 1 tab reproduces the documented anchor figures exactly:** CDKL2 at 0.653 in [0.588, 0.688], decided against 24 and contested by CDKL1 [0.484, 0.684].
- **A run clicked through the GUI with protein structures skipped scored CDKL2 on 5 of 7 dimensions (composite 0.61) instead of 6 of 7 (0.65).** That is `D-028`'s documented difference, reached by an explicit choice whose cost the evidence step had shown.

### Found while building, and fixed

- **`crates/sources/src/pdftotext.rs` read `/dev/urandom` with no platform gate.** It compiled on Windows and then failed every PDF conversion with a bare I/O error. It now uses `getrandom`, and the existing test pinning 128 random bits passes unchanged.
- **A finished run reported itself as running again** once the wizard took its outcome to show it, so after a failure the screen would have kept a spinner and a Cancel button. Completion is now tracked separately; a headless test caught it.
- **The first Windows CI run failed to build `dr-sources`' tests**, on two pre-existing Unix-only spots in `pdftotext.rs`: a test stand-in that writes a shell script with an executable mode, and a `mut` that only Unix uses. The stand-in and the six tests that drive it are now `cfg(unix)`, since a shell script is not a program on Windows.
- **`Ui::set_max_width(1100)` widened a column narrower than 1100**, pushing the content and the Next button off the right edge of the window. Seen in the first screenshot.

### Not verified

- **The Windows app has not been launched.** On PR #47 the `windows-latest` job builds the whole workspace, passes the `dr-console`, `dr-run` and `dr-store` tests, and builds the release `.exe` with its icon embedded (11 MB artifact). Nobody has opened that `.exe`, so no window, renderer or `windows_subsystem` behaviour has been seen. The rest of the suite drives stand-in shell scripts and is Linux-only.
- **`packaging/windows/install-dr-console.ps1` has never been run.**
- **The renderer fallback** (Windows starts on wgpu, then relaunches once with OpenGL if that fails) **has never been triggered**, and nothing has been tried over Remote Desktop.
- **No window has been opened on a desktop.** Every screen was rendered off-screen through wgpu, in both themes, and looked at.
- **CI does not cover a successful run.** That needs a warm cache, so it is an `#[ignore]`d test that names the workspace it needs. `main.rs` is not covered either, since it needs a window.

### What the adversarial review of PR #47 found, and what changed

The review assumed the author was overconfident. Seven findings were real defects, every one now fixed and tested:

- **The export dialog described a different file.** It listed the stored case's HPO terms, treatments, sex and age as the CSV's contents. The CSV holds candidate rows only. The dialog now describes the file actually written, which is `D-042`'s error caught in the one screen read before sharing.
- **The Raw tab showed every patient field** while the PR said patient fields were masked. It masks them now unless asked.
- **"Run again with these inputs" silently cancelled a run in progress.** Replacing the wizard's state dropped the run's handle, which cancels it. Runs are now tracked apart from the wizard's setup (Decision 6), so a repeat sets up a second run beside the first, and a dropped handle's cancel is explicit.
- **A run that ended while a past run was on screen went unread** until the wizard was reopened. Progress is now read every frame, and the history panel shows a run in progress.
- **`bench run --live` recorded the default targets and signatures** whatever it ran with. Its configuration and its record are now built from one value.
- **Saving a typed case overwrote a different case with the same id**, which could be another patient's. It is refused now.
- **A relative workspace path was stored as typed**, so it resolved against the next launch's folder, the failure Decision 4 exists to prevent. It is stored absolute. Separately, a Windows verbatim path (`\\?\C:\`) had been refused as a network path.

Also fixed: Space Grotesk's copyright notice was missing from the bundled licence (OFL condition 2). "Stopped part-way" now reads "unfinished", because the store cannot tell a cancelled run from one still going in another process. The theme follows the operating system until one is chosen (Halyard's rule). The comparison now fails when the two runs were given different inputs. And `runs()` and `run()` share one query.

**Reverses if:** a second entry point needs a default the command line does not have, which would mean the run belongs in its own spec field rather than in the app. Or `OQ-32` decides a stored run may not sit in a workspace folder, which would move the store and the private cases.

---

## D-078 — `OQ-36` resolved: records and drugs are counted apart, and a label that names another product does not lend it its identity

**2026-11-20 · Status: built and measured on the same UTC cache date as `D-077`'s A/B · Resolves `OQ-36` · Opens `OQ-38` · No published figure moves**

### What this answers

A `WithheldCandidate` is one **record**, not one drug. The same compound reaches a target through more than one engine, and since `D-077` through more than one pathway node — on the ADSS1 anchor seven drugs each arrive through both IMPDH1 and IMPDH2, paralogs for which Open Targets lists the same inhibitors. The abstention tally counted records and called them compounds, so every population figure this repository has published about that tally reads as a drug count and is not one. That is `D-019`'s error, and `D-077` made it big enough to need deciding.

### Decision 1 — report both, and never silently pick one

`AbstentionStage::AllWithheld` carries `considered_compounds` and `eligible_compounds` beside `considered` and `eligible`, and the report line names both: `43 candidate record(s) over 28 distinct drug(s), all rejected. 25 record(s) are not approved drugs … leaving 18 record(s) over 12 drug(s) eligible`, with each slot tally labelled `record(s)`. Both are `#[serde(default)]`, so an older report loads with zeroes rather than failing — and a zero there is visibly not a count, because `considered` beside it is not zero.

The two other options were refused: merging the records would drop one of the two pathway nodes that reached the drug, and carrying every route on one record changes the shape of `withheld_candidates` for every reader to answer a question about counting.

### Decision 2 — one rule for "the same drug", and it is an accession

`CompoundRef::identity_key()` is that rule, shared by the tally and by `ScreenSummary` (which had been deduping shortlists on bare uppercased names). The accession where there is one, because identity is an accession and not a string (invariant 7); the uppercased name only where nothing resolved, which the doc marks as a fallback and not an identity claim.

**With one exception, which this work measured rather than assumed.** Keying on the accession alone merged products that are not the same drug: on the ADSS1 anchor, `MYCOPHENOLATE SODIUM` and `MYCOPHENOLATE MOFETIL HYDROCHLORIDE` both carry mycophenolate mofetil's UNII `9242ECW6R0`, and `ALLOPURINOL SODIUM` carries allopurinol's `63CZ7GJN5I`.

**And the cause is ours, not openFDA's** — the review of this change traced it, correcting this record's first account of it. `openfda::normalize_drug_name` strips a hand-written suffix list (` HYDROCHLORIDE`, ` HCL`, ` SODIUM`, ` POTASSIUM`, ` SULFATE`, ` MALEATE`), and `urls::label_by_generic_name` normalises **before** building the URL. So `MYCOPHENOLATE SODIUM` asks openFDA for `MYCOPHENOLATE`, gets three mycophenolate mofetil labels, and the identity is read off them. openFDA answered the question we asked. Three consequences follow and only the first is addressed here: the identity, **the Slot 4 hazard scan, which reads that same base product's label sections**, and the cache key, which cannot tell `ALLOPURINOL SODIUM` from `ALLOPURINOL` at all because the URL is already normalised — so invariant 4's `(source, query, date)` records one query for two compounds. It is the `unii[0]`-on-a-combination family of defect, one step over: **the label we matched is not always the product we asked about, and here it is our own query that made it so.** `CompoundRef` already records the discrepancy (`resolved_as`, `name_differs_from_label()`), so the key uses the accession **only when the label agrees with the name we searched for**, and the record's own name otherwise. That over-counts a genuine synonym and never merges two different products, which is the direction a reader deciding what to screen can live with. The measured difference is not small: keying on the accession alone moved the screen totals from 466 to 459 pairs waiting and 288 to 281 unblocked — figures `D-074` and `D-077` published — and the label-agreement rule restores both.

### What this measured

Same UTC cache date as `D-077`'s A/B, warm, 16 of 16 entries, 0 failed. **Every scored figure is identical to the merged arm** — abstention 16/16, 13 positives, 19 negatives, 0 false positives, 0 unlabeled emissions, recall @1 0.0% — and so is the whole screen block: **19 screens, 466 pairs waiting, 288 unblocked, 1,510 not clearing invariant 7, 0 unassembled**. Nothing published moves; what is added is the second count.

- **Considered: 2,111 records over 2,030 distinct drugs** (+81 records, 4.0%).
- **Eligible: 530 records over 500 distinct drugs** (+30 records, 6.0%).
- The gap is concentrated where `D-077` widened the audit: the two Rett entries (BM-M016, BM-M025) are **43 records over 28 drugs**, 18 records over 12 eligible drugs; BM-M020 is 821 over 798; four of the eleven entries have no duplicates at all.
- **`D-077`'s conclusion holds under either count:** Slot 2 and Slot 3 each block 100% of the eligible population, 530 records and 500 drugs alike, so closing one alone still moves emissions from 0 to 0.
- The ADSS1 anchor's Engine P records are **23 over 16 drugs**, which is the figure `D-077` reported from a throwaway probe that deduped by name — so that number survives, now computed by the code and by the rule invariant 7 asks for.

### What the cleanup review changed, and what it recorded instead

The counts themselves survived four angles of review unchanged, and these came out of it:

- **One state instead of two `Option`s.** `considered_compounds`/`eligible_compounds` could represent a `Some`/`None` mixture nothing produces; `DrugCounts::NotCarried | Counted { considered, eligible }` cannot, and `NotCarried` is the serde default for the same reason `WithheldSafety::NotRecorded` is (`D-076`, the commit before this one).
- **Three enums tripped clippy's size lint** when the counts were added, and the first fix was three `#[allow]`s. The variant's size is two `SlotTally`s, so boxing them fixes all three and `Box<T>` serialises exactly as `T` — the report's shape is unchanged, the one reader derefs, and no `allow` remains in the tree. Measured: `AbstentionStage` 232 → 72 bytes.
- **The dedup scan allocated a key per existing entry per record**, which made it quadratic in allocations as well as comparisons (~6,200 per run against 466 before). Each entry's key is now held beside it.
- **Three test fixtures were asserting that different drugs are one drug** by handing every name one accession, which is what the new rule reads. Each now names its own, from the values already in the tree, and **one of the UNIIs this record's first draft put in a fixture was typed from memory and wrong** — metformin's is `786Z46389E`, as two other files in this repository already say. A fixture that mints an accession *from a name* was also refused: it is the constructor invariant 7 forbids, and it collides on this decision's own motivating pair, since `MYCOPHENOLATE SODIUM` and `MYCOPHENOLATE MOFETIL` share their first ten characters.

**Recorded and not fixed:** the emitted-candidate dedup in `crates/layer3/src/lib.rs` still keys on an uppercased name, so `identity_key()` is the rule for the withheld tally and the shortlist but **not** for the list a clinician reads — a change there needs its own measurement, and two of that set's readers hold only a bare name. `AssembledShortlist::considered` and `not_approved` are also per-record while the entries beside them are per-drug, so **`D-074`'s "1,510 considered compounds" is a record count**; the renderer now says `record(s)` where it said `compound(s)`. And `identity_key()` returns a `String`, which erases whether an accession or a name produced it — the split would be worth reporting, and **65 of the 483 openFDA responses that returned a label on 2026-11-20 name a product whose suffix `normalize_drug_name` strips**, so it is not a rare path. Both belong to `OQ-38`.

### Reverses if

- The resolver stops matching another product's label. Then the label-agreement exception costs precision for nothing, and the key should be the accession outright.
- A reader starts quoting the drug count as the population a slot tally is over. The tallies are over **records**, and that is what their labels say; a slot tally over drugs would need a rule for a drug whose two records disagree, which nothing here has.

---

## D-077 — `OQ-31` resolved: every Engine P comparator is audited, and the allowlist was hiding allopurinol

**2026-11-20 · Status: built and measured by a controlled A/B on one UTC cache date · Resolves `OQ-31` · Opens `OQ-36` · No metric moves; the abstention tally's population grows 10%**

### What this answers

`crates/layer3/src/lib.rs` ran the Engine P counter-evidence audit only when the comparator's name was `OXYPURINOL` or `D-RIBOSE`, and the live path asked openFDA and PubTator about exactly those two names. Two rules forbid that: a compound recognised by the shape of its name is what invariant 7 bans, and a check skipped before any evidence is read leaves no trace, which is `D-020`. The consequence `OQ-31` named is now measured: **the blinded CDKL5 run surfaces `ALLOPURINOL` against XDH through Engine P, and the report contained no record of it at all.**

### Decision — both sites take every comparator

The audit loop drops the name test, and `pairs_to_check` pushes every `(comparator, pathway_node)` pair so the audit can read a label the run actually fetched. Engine P hands the builder a target justification and a safety verdict and **never** a `MeasuredEffect`, so Slot 2 blocks every comparator: this can add withheld records and can never add an emission. Two tests that pinned the old behaviour — one asserted Febuxostat never appears among the withheld candidates — now state the contract instead.

### What this measured

**Controlled A/B, one UTC cache date, only the binary differing.** Note the instrument: `Cache::get` keys the date in **UTC**, so fetches made before 16:00 local land in the next day's cache directory; both arms ran against the same one. The generated set replayed **100% cached in both arms, 16 of 16 entries, 0 failed**.

**Nothing a reader scores moves.** Identical in both arms: abstention 16 of 16 (5 no target, 11 all withheld), 13 positives scored, 19 negatives rejected, 0 false positives, 0 unlabeled emissions, recall @1 0.0%, and the whole screen block (19 screens, 466 `(entry, drug)` pairs waiting, 288 unblocked, 1,510 not clearing invariant 7, 0 unassembled). The screen figures cannot move: an Engine P record carries the **disease gene** as its target and a shortlist is filtered by its screen's target accession, so those records never reach one.

**What grows is the abstention tally's population**, which is the tally `CLAUDE.md` says to quote when asking what evidence is missing. Over the 11 `AllWithheld` entries: considered **1,991 → 2,111** (+120), eligible **481 → 530** (+49), not clearing invariant 7 **1,510 → 1,581** (+71). Five entries changed: BM-M016 and BM-M025 both 13 → 43, BM-M020 770 → 821, BM-M030 149 → 152, BM-M032 574 → 580.

**The binding claim survives the wider population.** Over the eligible population, Slot 1 blocks **0 of 530**, Slot 2 **530 of 530 (100%)**, Slot 3 **530 of 530 (100%)**, and Slot 4 fails **203 of 530 (38.3%)**, against 187 of 481 (38.9%) before. So `D-031`'s conclusion — closing `OQ-13` or `OQ-14` alone moves emissions from 0 to 0 — holds on a population 10% larger, which is the first time it has been checked against candidates this gate used to skip.

**Cost.** Generated set: **7,618 → 7,858 requests (+240, +3.1%), every one of them a cache hit**, 3m04s → 3m14s — the comparators the audit now asks about had already been fetched by other engines in the same run. Across all five runs the change caused **138 new cache entries (69 openFDA labels, 69 PubTator `CAUSE` queries)**, essentially all of them from the anchors, whose purine-pathway comparators no other engine asks about.

**Anchors.** CDKL5 withheld 32 → 36 (Engine P records 1 → 5), ADSS1 15 → 36 (2 → 23). **No emission changed anywhere**: `Allopurinol` on CDKL5 and `Metformin` on ADSS1 in the curated arms, zero in the blinded arms, exactly as before. In the blinded CDKL5 run `ALLOPURINOL` is now a withheld record against XDH — identity resolved as `Approved`, **Slot 4 passed**, blocked by Slots 2 and 3 — next to `ALLOPURINOL SODIUM`, which carries its own UNII and is a separate Open Targets drug. Of the new records, 2 of 5 (CDKL5) and 14 of 23 (ADSS1) resolve to an approval; before this, neither allowlisted name resolved at all, because no SPL label matches `OXYPURINOL`.

**What the wider audit did *not* find.** `evaluate_counter_evidence` is called with `CounterLiterature::NotSearched` and an empty relation list, so it can only match the four hand-written audits (`D-061`). **27 of the 28 new records carry zero counter-evidence items**; the one that carries any is `OXYPURINOL`'s Sekine 2023 audit, which was already there. So what this bought is the *record*, not a new contradiction — the skip is gone and the silence is now an explicit "nothing found" rather than an absence (`D-020`). A wider audit over fetched relations is `OQ-28`'s question, not this one.

### What the cleanup review found, and what it did not fix

**The allowlist did not go away; it moved one function deeper and got looser.** With `CounterLiterature::NotSearched` and an empty relation list, the only counter-evidence a comparator can reach is one of three curated blocks gated on `comp_upper.contains("OXYPURINOL")`, `contains("ALLOPURINOL") && sym == "CDKL2"` and `contains("METFORMIN") && sym == "ADSS2"` (`crates/layer3/src/counter_evidence.rs:232`, `:250`, `:267`). **A substring test on a compound name is a weaker version of the equality test this decision deleted**, and it is the same shape invariant 7 bans — which is why 27 of the 28 new records are empty. The honest statement of what `D-077` bought is therefore narrower than "every comparator is audited": every comparator now reaches the audit, and the audit still recognises three pairs by name. Keying the curated audits by `(CompoundAccession, gene accession)` from a loaded table, with a state separating "no table loaded" from "no audit for this pair" the way `EmaLookup` does, is `OQ-37`.

**The same cap, written twice, in the same function.** Engine K's `take(3)` was duplicated between the loop that asks for a direction check and the loop that writes the record. If they ever disagreed, `safety_map.get()` would miss and the new `D-076` field would report "no verdict for this pair" about a pair nobody asked about — `D-020`'s shape stated as a finding. It is now one named constant read by both, which is the structural half of this decision applied to its neighbour.

**Measured and deliberately not fixed:** `run_direction_check` fetches a label and a PubTator `CAUSE` query that are both keyed on the compound alone, while `safety_map` keys on `(compound, target)` — so the same compound reached through two pathway nodes re-reads and re-parses both documents. On the ADSS1 anchor that is 7 duplicate pairs, 14 redundant reads, up to ~800 KB of re-parsed JSON; openFDA responses in the live cache average 55.6 KB. An in-process memo would remove it, **and would change what `TrafficCounts::cache_hits` means** — the instrument `D-052` added and this record quotes. That is a decision about an instrument, not a cleanup, so it is recorded here rather than taken.

**One more decide-by-name, upstream:** `crates/layer2/src/pathway.rs:149` synthesises the D-ribose comparator from `node.symbol == "AMPD1"` and writes `max_clinical_stage: "APPROVAL"` as a literal, which is what makes `is_approved()` true for it; `curated_pathway_partner_nodes` is a gene-symbol allowlist returning an empty vector for every gene but the two anchors. Invariant 7 still gates emission (D-ribose resolves as `ambiguous_combination` and is not emittable), so this is not a correctness bug — it is the same shape one layer upstream, producing the input Layer 3 just stopped filtering by name.

### What this opens — `OQ-36`

On the ADSS1 anchor the 23 Engine P rows are **16 distinct compounds**: seven drugs appear twice, each reached through **both IMPDH1 and IMPDH2**, which are themselves paralogs for which Open Targets lists the same inhibitors. The withheld list has always been per *row* — a compound reaching a target through two engines already produced two records — and the abstention tally counts rows, so `considered` now double-counts those seven. That is `D-019`'s population question in a new place, and it is **not** fixed here: merging the rows would drop one of the two pathway nodes, and carrying both on one record is a report change that needs its own decision. **Quote the distinct count when asking how many drugs were considered.**

### Reverses if

- A pathway node turns up with hundreds of known drugs. Then the per-comparator direction check stops being nearly free, and the right answer is to bound it by something principled — the node being a case target, say — rather than by a name list.
- `OQ-28` decides that the audit reads fetched relations. Then the 27 empty records become 27 real audits, and the cost and the value both change; re-measure rather than assume this record's figures carry over.

---

## D-076 — A withheld candidate carries the verdict its Slot 4 state came from

**2026-11-20 · Status: built; report-only, no gate changed and no metric moved · Closes the hedge `D-075` had to write · Opens nothing**

### What this answers

`D-075` prints, under any shortlist showing a drug whose Slot 4 passed, what that passage does and does not cover. It had to say the discounted match "is not shown here", because **`WithheldCandidate` carried no `SafetyVerdict` at all**: `slots.safety_direction` says whether Slot 4 blocked and cannot say what the pass was built from. A hazard match the label's own indication accounts for is `SafetyFlagKind::DiscountedClinicalSetting` and **never blocks** (`D-039`), so a withheld drug can have a label that warns about the very phenotype being treated and a Slot 4 that passed — dantrolene's shape — and no part of the report said so. A sentence that has to hedge about its own report is the report's defect, not the sentence's.

### Decision 1 — two states, and the one bit that matters is not stored twice

`dr_core::candidate::WithheldSafety` is `NotRecorded | Evaluated { risk, flags }`, and **not** an `Option`. `NotRecorded` means "no verdict is carried here", which is true of a candidate no pass reached *and* of a report written before this field — so the serde default asserts nothing either way, unlike a default that would claim a check ran (`D-034`) or that Layer 1 abstained (which is why `layer1_targets` on the same struct is deliberately **not** defaulted).

**It was three states for an afternoon, and the review deleted one.** `NotEvaluated` — "no verdict was reached" — is derivable: `CandidateBuilder::slot_report` sets `safety_direction: Unfilled` exactly when the builder was given no verdict, so the variant wrote one bit a second time, which is the very argument this type uses to omit `direction_check_passed`. A test was holding the two in agreement; the agreement is now structural, and `WithheldCandidate::safety_summary()` reads the distinction off the pair of fields, where "nothing carried" plus a Slot 4 that ran means *this report does not say* and plus an unfilled Slot 4 means *no pass happened*.

### Decision 2 — the tier and the flags, not the evidence and not the verdict bit

`supporting` is left out because a run considers hundreds of candidates — 574 on BM-M032 — and copying every evidence record onto each would inflate every report and every stored run for a field a reader skims. `direction_check_passed` is left out because `slots.safety_direction` already reports it, and two statements of one fact drift (`D-035`).

### Decision 3 — the builder owns both projections, and the type lives beside the verdict

`slots` and `safety` are two projections of one `Option<SafetyVerdict>`, and `CandidateBuilder` already holds it. `CandidateBuilder::withheld_safety()` sits beside `slot_report()` and is called next to it at all four record sites, so a caller cannot assemble a reading that disagrees with the slot report about whether a check ran — the same move `D-037` made when it replaced `missing()`. The type is in `dr_core::candidate` next to `SafetyVerdict`, because it is a projection of a core type and says nothing about Layer 3; `dr_bench` and `dr_cli` were reaching into `dr_layer3` for it.

### Decision 4 — one writer for the flag ordering

`render_safety_flags` prints blocking flags first and labelled, and is now the only place that decides that, used by both the verdict view and the withheld record. The ordering **is** `D-042`'s decision — the report must name the flag that actually blocked and not the nearest string — so two copies of it would be two chances to lose it.

### What this measured, and what it did not

**Report-only: no gate changed, nothing was re-run, and no figure in this repository moves.** What the tests pin, after the review trimmed what they restated: over every withheld candidate of the offline Layer 3 run, a reading is carried **iff** Slot 4 was reached — so what the field adds over `slots` is the flags and never the fact that a pass happened; clozapine's record carries `RiskTier::High` and a blocking flag, which is what `D-042` asked a reader to be able to see; a pre-`D-076` record, with its shapes copied from the store fixture rather than invented, loads as `NotRecorded` and its summary says the report does not carry the reading rather than that no pass ran; and the wire shape is round-tripped, because an internally tagged enum is the one serde form with runtime failure modes. `cargo test --workspace` is 1,038 passed, 0 failed, 7 ignored.

**NOT verified:** what this looks like on a live population. The field is exercised by the offline run and by fixtures only; the next live run is the first time a reader will see it over hundreds of records, and that run is `OQ-31`'s A/B rather than this record's.

### Reverses if

- Report size becomes a problem. Then carry only the flags that are not `Informational`, and say in the report that the rest were dropped — never drop them silently, which is `D-039`'s own rule.
- A second producer of withheld records appears that does not go through `CandidateBuilder`. Then `withheld_safety()` stops being the only door and the agreement with `slots` is back to being a convention.
- A reader needs the label section a flag came from. That is a different field on `SafetyFlag` and a different ask; `D-039`'s conjunction is decided on the section, so the section is the next thing a reader of a discounted match will want.

---

## D-075 — `OQ-35` resolved without a rule: proportionality is the reader's judgement, and the output says what Slot 4 asked

**2026-11-19 · Status: decided; one sentence added to the screen output, coupled to a predicate by test · Resolves `OQ-35` · Adds no data source, changes no gate, moves no metric**

### What this answers

`D-074` made the screen shortlist the approved drugs a run already could not emit, and on the CDKL5 anchor the two drugs blocked *only* by what the proposed screen would measure are `aminolevulinic-acid`, a glioma-surgery photosensitiser, and `vinorelbine`, a vinca-alkaloid chemotherapeutic. Both cleared Slot 4, correctly: Slot 4 asks whether the label warns about the phenotype being treated, in a section that blocks (`D-039`), and neither label warns about seizures there. `OQ-35` asked whether a cytotoxic may reach a screen shortlist for a child's quality-of-life case.

### Decision 1 — proportionality does not enter Slot 4

Slot 4's question is the phenotype-hazard question and it stays that. The two shapes a proportionality rule could take are both refused here: a drug-class keyword list is what `D-039` measured dead twice (discounting on indication overlap would have cleared clozapine; withdrawal attribution covers 0.2% of records) and is what invariants 6 and 7 exist to forbid; an ATC- or indication-derived signal needs a source this repository does not hold. **A gate we cannot source is a gate that would fail in an unknown direction**, and Slot 4 already carries one lesson about reporting a pass it did not earn (`D-020`).

### Decision 2 — the judgement stays with the reader, and the output now says what it is

`D-001` already puts it there: no output reaches a family except through a clinician. What was missing is that the output did not say what its own clearance covered. A drug marked `<= this screen is the only thing missing` reads as one experiment from a recommendation, and for a chemotherapeutic that is the wrong reading of a correct result.

`dr_core::screen::SLOT4_ON_A_SHORTLISTED_DRUG` is the sentence, printed under a shortlist exactly when `AssembledShortlist::lists_a_drug_whose_safety_check_passed()` holds and under a benchmark run's screen totals, whose `unblocked` figure counts exactly those drugs — a slot absent from `blocked_by` is one that is filled and passed, so that predicate is "this list shows a drug we cleared". **This is `D-035`'s shape with the sign reversed:** there, a gate failed closed and the report could not say so; here, a gate passes narrowly and the report presented it as a clearance. Both are a correct check whose meaning does not reach the reader (`D-050`).

### Decision 3 — the trigger that reopens this, and the reason the system cannot see it

This reopens when a cytotoxic or otherwise high-risk drug reaches **emission** — all four slots filled — because at that point the output is a recommendation rather than a proposal to measure something in a dish, and "the reader judges" stops being sufficient.

**Nothing in this system can detect that trigger.** `vinorelbine` is `RegulatoryStatus::Approved { pathway: NewDrug }`, the same status allopurinol holds, and `RiskTier` is set from hazard matches rather than from what kind of drug it is — so no field distinguishes a chemotherapeutic from an antimetabolite for gout. A human has to notice, and that is recorded here rather than papered over with a heuristic that would appear to work.

### What an adversarial review of this change found, and what it changed

Three defects in the change itself, all in the shape this repository keeps paying for — a correct check whose meaning does not reach the reader (`D-050`):

1. **The sentence asserted what the label contains, and it cannot.** `SafetyFlagKind::DiscountedClinicalSetting` never blocks (`D-039`), so a drug whose Slot 4 passed may have a label that warns about the very phenotype being treated — dantrolene's shape, the case `D-039` was written for. The first wording said the label "does not warn about this case's phenotype in a section that blocks", which is `D-042`'s error: a report speaking for a flag it did not read. It now says what the check **asked**, and says that a discounted match does not block and is not shown. **It is not shown because `WithheldCandidate` carries no `SafetyVerdict` at all** — so for a shortlisted drug the discounted match is invisible everywhere in the report. Plumbing that verdict onto a withheld candidate is worth doing and is **not** done here.
2. **The benchmark scoreboard had the same misreading at population scale.** `ScreenSummary::unblocked_by_a_screen` counts exactly the drugs whose Slot 4 passed, and the run total printed `288 unblocked by one screen` with nothing saying what that passage covers. The same sentence now prints under the screen totals — one statement at two sites, because two statements of one fact drift.
3. **An equal-distance tie between two routes to one drug was resolved by iteration order.** The same drug reaches a target through more than one engine; the shortlist keeps the record closest to emission, and at equal distance it kept whichever engine was pushed first. One route blocked by Slot 3 and another by Slot 2 are both one slot away and only the second is one this screen fills, so **whether a drug read as one screen away, and the run total summed from it, depended on engine order**. The tie now keeps the record this screen completes. **Measured on both anchors: the pattern does not occur** — one compound is considered twice for a target (ADSS1's `sirolimus`) and its two blocking sets are nested rather than equal — so no published figure moves, and the rule is monotone: it can only move a drug from not-unblocked to unblocked, so `D-074`'s 288 of 466 stands as a floor under it.

Also found: the guard that stops a drug with **nothing** blocking it being marked as needing only this screen (`all()` over an empty set is vacuously true) was live but untested, and is now tested; and an intra-doc link in `screen.rs` resolved to nothing. `cargo doc` under `-D warnings` still fails elsewhere in the workspace (`crates/core/src/candidate.rs`, `crates/rank/`), which is pre-existing and untouched here.

### What this measured, and what it did not

**This is a decision and one sentence of output; it measures nothing about the world.** No run was repeated, no gate changed, and no figure in this repository moves. Two tests couple the sentence to the predicate rather than restating it: a core unit test asserts the predicate is true for a drug whose Slot 4 passed, false when Slot 4 blocks, and false for an empty list (an unresolved compound is counted, not listed, so there is nobody to qualify); a render test asserts the sentence appears on the ADSS1 fixture and **disappears** when Slot 4 is pushed onto every entry's blockers, and the benchmark render test asserts the scoreboard carries it too. Two further tests came out of the review: one asserts the equal-distance tie gives the same answer in both insertion orders, one that a drug with nothing blocking it is not marked. `cargo test --workspace` is 1,035 passed, 0 failed, 7 ignored.

**NOT verified:** that a reader reads it. A note is not a gate, and this record claims nothing else. The two drugs remain on the CDKL5 anchor's shortlist, which is the intended outcome — a screen in a dish is not a prescription.

### Reverses if

- A drug whose own risk is disproportionate to a quality-of-life indication reaches **emission**. Then the question is no longer about a shortlist, and this decision does not cover it.
- A sourced drug-class or indication signal enters the repository for another reason. Then the proportionality question becomes answerable rather than merely askable, and Decision 1's refusal should be re-argued on the data rather than inherited.
- The note starts appearing on every shortlisted drug in every report and stops being read. A sentence printed everywhere carries no information; at that point it belongs once in the report header, not per screen.

---

## D-074 — The screen proposal is the deliverable, and it was five strings and one assay

**2026-11-19 · Status: built and measured on both anchors, one cache date, controlled A/B · Reads `D-044`'s gene class and `D-036`'s compound identity in the one output that can change a verdict · Opens `OQ-35`; closes nothing**

### What this answers

`D-073` ended by stopping: no corroboration between the sources this project can reach fills Slot 2, every benchmark figure in this repository emits nothing, and **what changes a case is a new measurement**. The output that names that measurement is `proposed_screens`. So it is not a side channel any more — it is the part of the report a reader acts on, and it had never been measured.

Measured on both anchors, 2026-11-19, warm cache, `layer3 run` with `--structures`, `--redundancy` and `--ema`:

| | CDKL5 anchor, screen for CDKL1 | ADSS1 anchor, screen for ADSS2 |
|---|---|---|
| shortlist printed | `aminolevulinic-acid`, `BRD-A47364545`, `oncrasin-1`, `vinorelbine`, `BRD-K18135438` | `sirolimus`, `fmk`, `sirolimus`, `wortmannin`, `garcinol` |
| of those, approved drugs | 2 of 5 | 1 of 5 |
| Broad screening-library ids | 2 | 0 |
| tool compounds | 1 (`oncrasin-1`) | 3 (`fmk`, `wortmannin`, `garcinol`) |
| listed twice | 0 | 1 (`sirolimus`) |
| recommended readout | identical string | identical string |

**Four defects, each in the line a human reads.**

1. **The shortlist was `hits.iter().take(5)`** — the first five Engine S signature hits in vector order, as bare `String`s. So the five drugs put in front of a reader as candidates for a wet-lab screen included two Broad screening-library ids that name no drug, four tool compounds, and one repeat that spent a slot. This is `D-036`'s defect — a candidate is a resolved, approved drug, not a string — fixed for `Candidate` on 2026-10-29 and left standing in this output, which is the same lesson-filed-against-an-instance error `D-033` records twice.
2. **Nothing said what the screen's result would reach.** `D-044` built `GeneClass` to say what "working" means for a gene and `Measurand::ceiling_for` to say how close a measurement gets to showing it. The screen read neither: one assay string for every case. CDKL1 is a kinase, so its abundance arm tops out at `expression_proxy` and the output never said so; for a transcription factor the functional readout is reachable from the same libraries and it never said that either. Twelfth instance of the class `D-050` names — information the types already carry that the code never read.
3. **Nothing said which slot a result would fill**, or what the result has to carry to fill it, although `MeasuredEffect::new`'s required arguments are exactly that list (`D-033`, `D-043`, `D-044`, `D-048`).
4. **The rationale cited `OQ-1`**, resolved on 2026-10-22 by `D-024`.

### Decision 1 — the readouts are derived from the gene class, and the ceiling is computed rather than restated

`dr_core::screen` holds `ScreenReadouts::for_class`, which returns two arms: the **abundance** arm, which is the quantity the paralog-upregulation route asks for and fills Slot 2, and the **functional** arm, which is what would reach `EvidenceCeiling::Functional`. Each arm states its `Measurand`, and the ceiling is computed from it by `Measurand::ceiling_for` — not stored next to it, because two statements of one fact drift, which is how `D-033` happened twice. `TranscriptReach` says whether the functional arm is a second analysis of the same experiment or a second experiment.

`GeneClass::Unclassified` returns **no functional arm**: a readout we could not derive is not an abundance readout, and `abundance_ceiling()` is `Undetermined` rather than a quiet `ExpressionProxy`.

**This plans; it does not gate.** A screen whose abundance arm tops out at `expression_proxy` is the screen to run anyway — `D-044` measured that gating on the ceiling withdraws both anchors.

### Decision 2 — the shortlist is the approved drugs the run already could not emit, with the slots that blocked each

A screen is worth running for the drugs that are waiting on it, so the shortlist is assembled from what the run holds: one `(compound, blocking slots)` pair per candidate considered for that target, through invariant 7's gate. Compounds that do not clear that gate are **counted and not listed — split by state**, because invariant 7's six states are six different claims and one "not approved" number flattens them. Measured on the CDKL5 anchor: of the 7 that do not clear it, 6 are `unresolved` and **1 is `ambiguous_combination` — `Adenosine`, whose only matching SPL label is a two-ingredient topical product.** Adenosine is an approved drug; what failed is our query, which is the `unii[0]`-on-a-combination trap this repository already documents. A bare count would have said the opposite of what is true about it (`D-023`). The order is a stated basis and not a score — fewest blocking slots first, then by name — because a drug on this list has an unfilled slot by definition, so there is no confidence to sort by and a position here is not a rank (`D-042`).

`Shortlist::NotAssembled` is a separate state from an assembled empty one, for `D-023`'s reason: Engine S proposes the screen before any compound is resolved, so an empty vector there would read as "no drug is waiting on this measurement" when it means nobody has looked. Layer 3 assembles it, because Layer 3 is where resolution and the other three slots live.

### Decision 3 — the screen states which slots a result could fill, and what the result must carry

`ProposedScreen::fills()` returns Slot 2 when the abundance arm's measurand can fill it, and Slot 3 **only when a tissue category chose the cell model** — tissue context is a match between two categories (invariant 6), and a generic model has no category to match. Never Slot 1 or Slot 4: neither is a question about a measurement in a cell.

Next to it the report prints `SLOT2_RESULT_REQUIREMENTS`, the four things a result has to carry: a magnitude with its direction and not a statistic, what it is a fold *of*, the condition it was measured at, and what was measured. `crates/core/tests/a_screen_states_what_its_result_must_carry.rs` names every argument of `MeasuredEffect::new`, so **adding a required argument there stops that file compiling**, and checks each requirement against what the constructor actually enforces.

### Decision 4 — the cell model carries the category that chose it, and the two ways of not having one stay apart

`CellModel` moves to `dr_core::screen` with the tissue table, and carries `resolved` (every category the case's labels resolved to) beside `basis` (the one that chose the model). A case whose labels resolve to a tissue the table has no model for is short a **model**; a case whose labels resolve to nothing is short a **tissue** (`D-023`). Both get the generic model and neither can promise Slot 3.

### Decision 5 — the benchmark report says what the run proposed measuring

`BenchmarkReport` carried no screens at all, so an entry that abstained and proposed two screens with four drugs waiting on them read identically to one that proposed none. That is `D-050`'s class — a thing the run computes whose outcome never reaches the reader — in the output `D-073` leaves as the deliverable. `ScreenSummary` rides on each `ScoredEntry` and is totalled over the run: screens proposed, distinct approved drugs waiting (distinct by name, because a drug reaching two of an entry's targets is one drug — `D-019`), how many of those one screen would unblock, and how many considered compounds are not drugs. Counts and not screens: the screens themselves are in the Layer 3 report, and a benchmark report is a scoreboard.

`shortlist_not_assembled` is counted separately and printed with the words "which is a defect and not a finding", because a non-zero there means Layer 3 did not apply the approval gate.

### What this measured, and what it did not

**Controlled A/B, same cache date, only the binary differing: the two anchor reports are byte-identical outside the screen block.** Emitted 1 and withheld 32 on CDKL5, 1 and 15 on ADSS1, in both arms. Nothing about ranking, emission or abstention moves, which is the point: this changes what the output *says*, not what it decides.

What the corrected output says, on the same two runs:

- **CDKL5 anchor, CDKL1 screen:** 2 approved drugs of 9 candidates considered for that target, 7 not approved and counted, and both approved ones blocked *only* by what this screen would measure. They are `aminolevulinic-acid` and `vinorelbine` — a photosensitiser and a vinca-alkaloid chemotherapeutic, both of which cleared Slot 4 for a CDKL5 case. The old output hid them among three unresolved strings; the new one puts them, and the question they raise, in one line. That question is `OQ-35`.
- **ADSS1 anchor, ADSS2 screen:** 2 approved drugs of 10 considered, 8 not approved, and **none unblocked by this screen alone** — `sirolimus`, which the old shortlist printed first and twice, is also blocked by `safety_direction`, and nothing said so. So the honest count of drugs this screen would unblock on that anchor is **zero**, where the old output implied five.

**At population scale, measured by the same controlled A/B over the 16-entry generated set** — one cache date, both arms fully warm and reporting identical traffic (`7,618 request(s): 7,608 cached, 10 live, 10 absent, 0 failed`), 16 of 16 entries run. **All 32 entry reports are identical field for field apart from the new `screens` block**, and every headline metric is unchanged: abstention 16 of 16 = 100.0% (5 no target, 11 all withheld), recall @1/@5/@10 0.0%, MRR 0.000, 19 negatives rejected, 0 false positives, 0 unlabeled emissions. What the run now says that it could not say before:

- **19 screens proposed**, across the 11 `AllWithheld` entries — 2 each where Layer 1 ranked two targets, 1 where it ranked one. The 5 `NoTarget` entries propose none, which is the correct shape: there is no gene to measure in.
- **466 `(entry, drug)` pairs waiting on a screen, of which 288 (61.8%) one screen would unblock on its own.** The run total sums per-entry counts that are each distinct by name, so a drug waiting on two diseases is counted twice; it is a count of pairs and not of distinct drugs (`D-019`), and the renderer now says so on its own line.
- **1,510 considered compounds did not clear invariant 7**, against 466 that did — 76.4% of the 1,976 considered, which reproduces the 76.8% this repository already records for the eligible split.
- **`shortlist_not_assembled` is 0.** Every screen the run proposed carries a shortlist that went through the approval gate, so none of the figures above rests on a stage that did not run.
- The two largest are BM-M020 (SERPINC1, 169 waiting / 109 unblocked / 594 not drugs) and BM-M032 (PLA2G6, 118 / 78 / 450); the smallest is BM-M013 (GUSB, 3 / 2 / 11).

**Not measured:** nothing here was run with `--l1000-cell-info` or `--transfer-threshold`, so `transfer_leads` is empty in every arm and this record says nothing about that half of the output (`D-067` measured it). One cache date. And **61.8% is a count of drugs, not a claim that any of them is worth screening** — a drug on one of these lists cleared invariant 7 and Slot 4 and nothing else, which is what `OQ-35` is about.

**Not changed:** the cell-model table is still four hand-written entries, and the assay strings are still hand-written. They are now *derived per class* and *named with their basis*, which is a different claim from being sourced — nothing in this repository cites a protocol for them.

### Reverses if

- A reader uses the shortlist as a ranking. It is ordered by distance from emission, which is not a scientific ordering; if it starts reading as one, drop the order and print it alphabetically.
- The tally shows that `not_approved` is almost everything for almost every target. Then the shortlist is a statement about the compound universe Engine S returns rather than about the screen, and the useful output is the funnel, not the list. **It sits at 76.4% today** (1,510 of 1,976 over the 16-entry set), so this is a trigger with a measured starting point rather than a hypothetical.
- A class's functional arm turns out to be wrong for a gene in it. The arms are per *class*, which is coarse by design (`D-044`); a gene whose assay does not follow from its class needs the assay recorded against the gene, not a finer class vocabulary.

---

## D-073 — Two tiers, and the probe that decides whether the lower one exists

**2026-11-19; amended, run, then corrected after two adversarial reviews, all on 2026-11-19 · Status: probe run; the Lead tier is NOT built; the bar sits above the data's own reproducibility ceiling · Closes `OQ-34` as moot · Withdraws one sentence of `D-072` and several of its own**

### Result, 2026-11-19: the bar is above the data's own reproducibility ceiling

**The Lead tier is not built. That is the pre-registered stop condition, and the reason is sharper than "the sources disagree".** Figures below are after two adversarial reviews corrected four defects in the instrument, each of which had moved a published number; the first write-up of this section is withdrawn and its numbers must not be quoted.

| | agreement | bootstrap over compounds | compounds | pairs | null (200 derangements) |
|---|---|---|---|---|---|
| **arm 2, any-tissue** | **0.5484** | [0.5355, 0.5610] | 155 | 623,133 | 0.5113 [0.4996, 0.5231] |
| positive control, arm 2 scope | **0.6470** | [0.6279, 0.6665] | 158 | 1,692,873 | 0.5022 [0.4895, 0.5148] |
| arm 1, tissue-matched | 0.5293 | [0.5079, 0.5541] | 23 | 56,312 | 0.4994 [0.4758, 0.5289] |
| positive control, arm 1 scope | **0.5470 — FAILS** | [0.4886, 0.6082] | 17 | 170,560 | 0.4610 [0.4300, 0.4953] |

**Arm 2 is the sound arm and it answers the question: no.** 155 compounds, 623,133 pairs, a positive control at 0.6470 whose interval does not overlap the cross-source estimate's. Two independent sources agree at 0.5484 against a 0.5113 null — above chance, and nowhere near 0.80.

**Arm 1 is NOT quotable, by this probe's own rule.** Its positive control returns 0.5470, under the 0.58 floor: L1000 does not reliably agree with itself at gene level in neural and muscle lines on this path. So the tissue-matched arm measures its own resolution limit as much as the sources, and the pre-registered arm-1-versus-arm-2 comparison cannot be made cleanly. **An earlier version of this section reported arm 1 as a clean fail and claimed its control passed; both were artifacts of the defects below.**

**The finding that actually settles it: the bar is above the ceiling.** The best agreement available anywhere in this measurement is **one source against itself at 0.6470** — and the pre-registered bar is 0.80. Two sources cannot agree better than one source agrees with itself, so **no amount of corroboration between these sources could reach 0.80**, independent of RummaGEO and independent of how many sources were added. In neural and muscle lines specifically the ceiling is 0.5470, barely above chance. That is a stronger and more useful statement than a cross-source rate, because it does not depend on the second source at all.

**Two reasons the ceiling is that low, and they are different in kind.**

- **The data.** `D-066` measured a 10.0% QC pass rate for NEU compound wells and 1.28 log2 median cross-well disagreement. The 0.5470 tissue-scope control is that observation arriving again by another route: **the tissue-matched signal this project most needs is the least reproducible part of L1000.**
- **The rule.** `D-073` pre-registered sign-only with no magnitude floor, deliberately, to avoid a knob. Measured consequence: **65.2% of arm 1's pairs are genes whose mean |z| is under 0.5** — genes L1000 reports as essentially unmoved, where no agreement is possible in principle. Agreement rises monotonically with |z|: 0.5125, 0.5402, 0.5544, 0.5746, and **0.7644 above |z| = 4**. That last band is **75% digoxin** on 225 pairs, so it is close to an observation about one cardiac glycoside and **is not evidence that the rule is the problem**. It is a hypothesis for a differently pre-registered test, and selecting that stratum as a result would be exactly the knob-turning this record exists to prevent.

**`D-066`'s 0.634 is a reference point, not a calibration, and this record previously said otherwise.** `D-066` measured level-3 well fold change, NEU only, counting only genes that moved at least 2-fold. The control here measures level-5 consensus z *signs*, over all genes, pooled across every line in the arm's scope. Four differences — data level, gene subset, tissue population, split unit. The control landing near 0.634 was a coincidence between two different measurements, and the sentence "bracketing the 0.634 `D-066` measured for that quantity" is withdrawn.

**Also withdrawn: the inference from cross-source being below within-source.** This record argued that independent noise around one true direction would close that gap, so the gap showed corroboration to be absent. That does not follow — a within-source split shares platform, cell line, dose and often plate, so shared systematic error inflates it, and cross-source sitting lower is expected even when both sources track the same truth. What the measurement supports is only the pre-registered statement: the sources do not agree well enough to clear the bar.

### What this means for the problem this record was opened to solve

The Lead tier existed because Slot 2 cannot be filled for brain or muscle targets from public data (`D-046`, `D-062`, `D-063`, `D-066`). Its bet was that **direction** would be available where **magnitude** is not. The bet is lost, and the two gaps differ:

- **Magnitude is missing because nobody reports it.** A number exists in a figure and never reaches retrievable text.
- **Direction is missing because it is not reproducible enough to corroborate.** Single-source direction is abundant — 31,771 compounds in L1000 level 5, 3,389 of them in neural and muscle lines — and its own split-half reproducibility is 0.647 pooled and 0.547 in those lines, both under the 0.80 bar a Lead would have to clear.

**So the system's abstention is not a defect in the software.** Every gate in Layers 1-3 could be perfect and the output would be the same. **What changes it is new measurement**, which is what `proposed_screens` (`D-067`) has been naming. `OQ-34` is closed as moot: there is no Lead tier to report.

**What this does NOT say.** It does not say either source is wrong or unusable; it says their directions are not reproducible enough to corroborate each other at the bar this record set. It does not test three independent sources — none was found (see the amendment). It does not test a tissue-matched direction against a *measured* one from a new assay, the one route left open and the one that needs a wet lab. It does not establish that a magnitude-filtered rule would fail, only that selecting one after the fact would be illegitimate. And it is **one run on one cache date**, with data in session scratch rather than on a dated cache key — so invariant 4's precondition this record set for itself was **not** met, and a re-run will re-fetch.

### Reverses if

- A new assay supplies tissue-matched direction or magnitude for a target of interest — `proposed_screens`' route, and the only one this measurement leaves open.
- A source appears whose own split-half reproducibility in brain or muscle clears 0.80. The ceiling argument above is what any candidate must beat, and it is a cheaper test than a full arm.
- A differently pre-registered test — magnitude-stratified, with its threshold and its denominator fixed in advance and its compound concentration reported — returns a different answer. The 0.7644/75%-digoxin band is the reason to consider one and is not a result.

---

### Amendment, 2026-11-19, before any scored run

**The three-source design is withdrawn and replaced by a two-source design: L1000 and RummaGEO.** Decided by the human on 2026-11-19 after the measurement below, in writing, and before any agreement rate had been computed in any arm. That ordering is the point of this record, so it is stated first, and stated exactly: **no agreement rate existed before this amendment, so no threshold here was chosen with knowledge of a rate.** The weaker, true form matters — the amendment *was* made knowing the compound ceiling was 24, and it re-affirmed a floor stated in pairs, which that ceiling makes easy to clear. Keeping a threshold while knowing the measurement that makes it easy is still a choice made with knowledge.\n\n**Two further disclosures, because a pre-registration that hides its own edits is worth nothing.** (a) The committed probe printed `NO VERDICT` whenever the negative-control arm had not run, whatever the agreement. **Forty seconds after arm 1's first scored figure, that rule was rewritten** to print `NO-GO` on a missed bar without the negative control. The substance was already in Decision 4 below, written before any run — "a fail is n >= 100 with agreement under 0.80" — so the edit brought the code to the record rather than the record to the result; but it happened after a figure was seen and must be on the record. (b) The positive control's pass cut, `CONTROL_FLOOR = 0.58`, appears in no decision record and was chosen by the author of the probe. It gates whether this file's output may be quoted, not whether the probe passes, and it is now named in the source rather than buried in a comparison.

**Why.** The original design assumed a third independent source was a matter of picking one. Five candidates were examined and **three were actually retrieved and measured** — the two that were not are the two that fail hardest, so this is not a claim about all five:

| candidate | retrieved? | independent | human brain/muscle coverage |
|---|---|---|---|
| PharmOmics | **no** — 401 on every path, no auth challenge | yes | unmeasured, because unretrieved |
| ChemPert | **no** — excluded before fetching | **no** — ingests L1000 level 3 | unmeasured |
| CTD chem-gene | yes, 1,034,172 human expression rows | yes — curated from papers, not arrays | **none — no tissue or anatomy column** |
| CREEDS | yes, both files, **5,170 records** | partly — GEO substrate, `geo_id` present | 382 brain/muscle records, **81 drugs, 13 human** |
| EBI Expression Atlas | yes, 4,562 experiments, 860 with a `compound` factor | partly — matches are `E-GEOD-*` imports | **13** human differential |

**The three-way overlap in brain or muscle is 3 compounds counting every organism** (clozapine, dexamethasone, metformin — the last on a mouse record) **and 1 restricted to human records** (dexamethasone). The probe compares human L1000 against human RummaGEO, so the human figure is the one that bears on it. Two-source RummaGEO ∩ L1000 is 24 tissue-matched, 109 any-tissue.

The positive control passed on the same client in the same session, so PharmOmics' 401 is a claim about their server (`D-046`) — **and it is not a claim that PharmOmics does not exist.** It is published and may simply be closed or down; `docs/data-sources.md` says to re-check. Wherever this record says "no third source exists", read the full claim: **none was found that is retrievable, independent, and covers human brain or skeletal muscle at scale.**

**What the amendment does NOT change.** The agreement bar stays at **0.80**, the denominator floor stays at **100 held-out pairs**, the single-source baseline stays at **0.634**, the agreement rule stays sign-only, the Tahoe-100M negative control arm stays required, and both arms — tissue-matched and any-tissue — stay as named. **The independence check as this record first described it was never implemented, and that is corrected here rather than quietly.** A per-claim GSE overlap is not computable from these two inputs: a RummaGEO claim names its GSE and an L1000 level-5 claim does not. What `--independence` does instead is a source-level check — LINCS's own series `GSE92742`, `GSE70138` and `GSE106127` must be absent from RummaGEO's metadata, and **measured, all three are absent**, so the two sources do not share the LINCS studies. Describing a check that did not run is the defect this repository names most often; it is this record's turn to have made it.

**What it costs, recorded here so it cannot be forgotten when the number is read.** Two sources means the "majority vote" of `D-073`'s method degenerates to pairwise agreement: holding one of two out leaves exactly one voter. That is not a defect — it is precisely the statistic `D-066` measured within L1000 — but it means **no tie can ever occur and every disagreement scores as a miss**, and it means the result answers "do these two sources agree" rather than "does corroboration across independent sources work". The second question is the one the Lead tier's rule is written in, and this amendment gives up on answering it.

**The unit problem is noted and NOT fixed.** The floor is stated in pairs while the resource that binds is compounds, and the bootstrap resamples compounds because genes inside one signature are correlated. 24 compounds can yield thousands of pairs behind a wide interval. The human was offered the choice to fix this first and chose to run instead, so **the bar stays as written and the probe prints the compound count and the compound-level bootstrap interval beside every rate**, flagging when that interval straddles 0.80. Printing the pre-registered interval is reporting, not a new gate; a reader who sees a point estimate over 0.80 with an interval from 0.6 to 0.95 can see what it rests on.

**One option was ruled out by a measurement already in hand**, and is recorded so it is not revisited as though it were open: weakening a Lead to a single-source direction is achievable at scale — L1000 alone has 3,389 compounds in NEU/NPC/SKB — and `D-066` measured single-source agreement at **0.634**, so it would ship a claim wrong about one time in three against this record's own 0.80 bar.

---

Everything below was fixed before any data was pulled. That is why it is written here rather than next to a result: a threshold chosen after seeing the number is not a threshold.

### What this is answering

Blind, the system emits nothing, and that is not a defect in the gates. Slot 2 asks by how much a compound changed a gene, with a citation, for a brain or skeletal-muscle target. That quantity has now been looked for four independent ways and is not in public data for this class of target:

- `D-046` — the literature does not report it. The retrieved full text of the three anchor pairs carries **65, 81 and 77** magnitude-bearing sentences naming **none** of those pairs, while the control pair returns 4–6 on the same binary, cache date and code path.
- `D-062` — the replication rule the human chose takes tissue-matched L1000 Slot 3 fills from **8 to 0**.
- `D-063` — a tumour-line direction transfers to neurons or muscle at **w = +0.020 to +0.039**.
- `D-066` — L1000 level-3 fold change in neurons agrees with itself at **0.634** against a **0.521** null, median cross-well disagreement **1.28 log2 (≈2.4-fold)** — wider than the **2.53x** the CDKL5 anchor's Slot 2 rests on. NEU QC pass rate **10.0%**, and neither anchor drug is profiled in a relevant tissue.

So the four-slot contract is not wrong. For this class of target it is asking for something that exists only in an unpublished screen or in an experiment nobody has run. A system that says so and stops is a real result (`CLAUDE.md`, abstention). A system that *only* does that is not useful to the team, which is the gap this record addresses.

### Decision 1 — Two tiers, and the top one does not move

`Candidate` keeps all four slots and invariant 1 is unchanged: an empty slot blocks emission. Nothing below weakens it, and **no Lead becomes a Candidate by accumulating sources** — that is invariant 2's shape, and `D-068`'s for `FigureReading`.

A **Lead** is a second, lower output: a direction supported by at least two independent sources, with Slot 4's audit passed, and **magnitude stated as unknown rather than estimated**. `proposed_screens` (`D-067`) is the existing seed; it already carries the "here is what would decide it" half.

How a Lead is ranked, printed and audited is **not designed here** — that is `OQ-34`. Designing it before the probe returns would be building the thing the probe exists to question.

### Decision 2 — The probe, and the one claim it measures

One claim is load-bearing for the entire tier: that independent public sources agree on direction better than chance, in the tissues that matter. If they do not, a Lead is noise with citations attached, which is worse than abstention.

**Held-out test.** Take compound→gene pairs where at least two of three sources each state a direction in a brain or skeletal-muscle context. Hide one source's claim, predict its sign from the others, score agreement. **Null:** the same procedure with source labels shuffled.

**Sources,** chosen for carrying no shared primary data:

- **L1000 / CMap** — already in the repo.
- **RummaGEO** — gene sets computed from GEO studies.
- **PharmOmics** — drug signatures across tissues.

**Independence is checked, not asserted.** Overlap the GEO accessions behind each claim and drop any source pair that shares a study. **ChemPert is excluded** despite being by far the easiest ingest, because it ingests L1000 level-3 data: agreement between the two would be partly one source agreeing with itself, and the `≥ 2 independent sources` rule would be unstatable.

**Tahoe-100M is the negative-control arm.** `D-063` measured cancer-line transfer at w = +0.020 to +0.039, so it should fail. A probe whose negative control also passes has measured something other than what it claims — `D-046`'s positive-control rule run in the other direction.

Neither RummaGEO nor PharmOmics is in `docs/data-sources.md`, neither has ever been fetched by this pipeline, and the counts read off each project's own documentation on 2026-11-19 are **not** repo figures. No number from either may be quoted until it has been retrieved on a dated cache key (invariant 4).

### Decision 3 — Thresholds, fixed now

- **Denominator floor: 100 held-out pairs.** Below that the probe reports **no denominator** and decides nothing; it does not report a rate. `D-023`'s rule — a measurement too thin to show the effect is not a negative result.
- **Pass: held-out same-sign agreement ≥ 0.80**, with the single-source baseline of **0.634** cleared and the Tahoe arm failing.
- The bar is set by **usability, not detectability**. At 0.80 one Lead in five points the wrong way, and that is the loosest this project's own stated failure mode tolerates: emitting a confident candidate someone acts on.
- **No significance test decides this.** With a large denominator, 0.53 against a 0.52 null is significant and useless — `D-033`'s substitution of a statistic for an effect size, already made twice in this repo.

**Agreement rule: sign only, no magnitude floor.** Any source stating up counts as up, whatever the size. The Lead tier asserts a direction and explicitly states magnitude unknown, so this measures the thing that would actually ship, and it is the only rule here with no free parameter. Every alternative introduces a knob, and a knob on a go/no-go probe is a knob that gets turned until the probe passes. `D-066`'s 1.28 log2 median disagreement is why a modest floor would not help anyway: it admits most of the disagreement while shrinking the denominator.

### Decision 4 — What a fail means, named before the data

Two arms, both fixed here and neither added later:

1. **Tissue-matched** — the test in Decision 2.
2. **Any-tissue** — identical, with the tissue-match requirement dropped.

If arm 1 fails and arm 2 clears 0.80, the failure is **localised to tissue coverage rather than to the method**: the tier works where tissue data exists and the gap is coverage. That is itself a finding and it is reportable.

If both fail, **stop**. No third arm. The Lead tier is not built, and the reportable output stays the abstention report with its stage breakdown plus `proposed_screens`.

Arm 2 is named in advance precisely so it cannot become a ratchet. It is named at all because this repo has twice mistaken a coverage artifact for a fact about the world: `OQ-14` was recorded as a data problem on a count of what we had asked for rather than what L1000 holds (`D-059`), and `D-046` found two retrieval defects each independently sufficient to produce a false zero.

**A fail is n ≥ 100 with agreement under 0.80.** An empty denominator is not a fail, and must not be written up as one.

### Decision 5 — Labels for the ranking half, and the condition on using them

`D-072` measured **one** informative ranking against a bar of **12**, and that one is circular: PMID 38326557 makes CDKL2 the answer and is also the provenance of two of its dimensions, 0.30 of the scale. Published paralog-buffering benchmarks are the route past hand-curating eleven more answers, and this repository already lists one: `docs/data-sources.md`'s **De Kegel/Ryan and Venkatesh 2024** buffering and protein-compensation sets, under Layer 1, marked `web download` and never exercised.

Two conditions:

- They are labelled a **fitness-context** label set, never a neuronal one. The readout is proliferation in cancer lines, which is `D-024` exactly: a null there is uninformative about a neuronal target, not negative. A vector fitted on them is a fitness-context vector and must print as one.
- **Dimension 7 is held out of any fit against them.** Dimension 7 loads a paralog screen with the same readout, so fitting it to these labels is fitting a dimension to its own source.

Plus a small hand-checked control set: every answer carrying a retrieved source, the two anchors present as two of N and never tuned on. `OQ-33` is unaffected — a `Fitted` vector never converts to `Designed` (`D-072`), so no fit against these labels can be mistaken for a derivation of the designed seven.

### Decision 6 — The Rarebase screen is a prospective test, not a dependency

The CDKL5 anchor's 2.53x traces to an unpublished screen (`D-057`), so nobody outside that collaboration can check it. Plan on public data. If the screen arrives, **freeze and record the predictions before opening it** — that converts it from a source into the only genuinely blinded test this project is likely to get.

### One sentence of `D-072` is withdrawn

`D-072` says `D-019`'s trick does not apply "because no resource publishes 'the paralog that compensates for gene X'." **That is false, and it was refutable from inside this repository.** `docs/data-sources.md`'s Layer 1 table has carried a row for **UCD paralog-buffering / protein-compensation sets, De Kegel/Ryan and Venkatesh 2024**, since 2026-10-09 — a resource that publishes buffering pairs, listed in our own source inventory, in the file a claim about what sources exist should be checked against first. The survey behind this record named a second such set; it has **not** been checked against `docs/data-sources.md` or retrieved, so it is not cited here. One verified counterexample is enough to withdraw the sentence. What is true is narrower and is Decision 5's condition: what they publish is a **fitness-context** answer, so they close the label gap for a fitness-context vector and not for a neuronal one. The bar of 12 is reachable without hand-curating twelve answers; it is not reachable without labelling what those twelve are about.

### Reverses if

- Both arms clear and the tier still emits nothing the team uses — then the gap was never direction agreement, and `OQ-34` is the wrong question to have opened.
- A per-gene fold-change route appears for brain or muscle (`OQ-16`). That would fill Slot 2 directly and make the lower tier unnecessary rather than merely unmeasured.
- The thresholds change. They may, by a person, in writing, **before the probe runs**. Changing them afterwards is not a decision, it is a result.

---

## D-072 — Phase 3: a weight is a claim with a provenance, and the labeled set cannot fit one

**2026-11-16, revised 2026-11-17 after adversarial review · Status: built; the trainable-weights precondition is measured and NOT met · Builds `ARCHITECTURE.md` §8's `rank/` and §9's Phase 3 · Evidence-store schema 1 → 2 · Opens `OQ-32` and `OQ-33`; closes nothing**

*Revised 2026-11-17.* Two adversarial reviews of this commit — one over the code, one over its claims — found a false finding, a citation attached to a claim its paper does not make, a vacuous disclosure predicate and a double-counted population. **Three sentences of this record as first written were wrong and are withdrawn in place below**, each marked: the "reassuring half" of the decidability finding, the attribution of the designed weights to `ARCHITECTURE.md` §3.1b, and the claim that both paralog answers are circular. The defects they describe are fixed in the same commit; the withdrawn text is kept because a decision record that quietly replaces its own wrong sentences is worth less than one that says which it got wrong.

§9's Phase 3 is "trainable weights **once the labeled set supports it**, held-out validation, provenance hardening, and whatever access control the foundation-facing use case will need." Three of those four are built here. The first is built *and refused*, which is the result.

### The seven weights were a private constant, and that was fine for exactly one of them

`crates/layer1/src/paralog.rs` held `const WEIGHTS: [f64; 7]`. Every composite figure in `CLAUDE.md`, `D-030`, `D-044` and `D-047` — 0.653, 0.584, 0.542, the 0.346 overlap, the 0.034 assay bound — is a share of that constant, and no report has ever printed it. One vector makes that survivable. A second does not: a fitted vector and a designed one produce different numbers from identical evidence, and before this change they would have been the same type, the same JSON and the same report line.

So `crates/rank` is now a crate, and a `WeightVector` carries a `WeightBasis`:

- `Designed` — hand-set. **Valid only for exactly those seven numbers**: a file claiming `designed` with different weights is refused by the constructor, so "these are the designed weights" is checkable rather than assertable. **It is not "argued for in `ARCHITECTURE.md` §3.1b", which this record said first and which is false**: §3.1b argues for the seven *dimensions* and states no weight anywhere, and no decision record derives these values. `crates/rank/src/weights.rs` is their only source, so the constructor checks them against themselves — `D-057`'s rule broken by the module written to enforce it. "Designed" means hand-set and never re-derived. Writing the derivation down is `OQ-33`, and the printed label now says `designed (hand-set; D-072, OQ-33)` rather than citing a section that does not carry the numbers.
- `Fitted(FitProvenance)` — the date, the labeled set, the arm, the train and held-out ranking counts, both losses, and the coverage diagnostic below.

Neither converts into the other. That is invariant 2's shape applied to a weight: a number measured on one label must not become indistinguishable from one a person defended.

`CompositeScore` and `RankDecision` moved to `dr_rank` unchanged, `dr_layer1::paralog` re-exports them, and `composite()` became `composite_under(&WeightVector)` at every one of its call sites. There is deliberately **no** `composite()` that reaches for the designed vector on a caller's behalf, and `Layer1Inputs` lost its `Default` for the same reason — that is `D-028` exactly, where an inner layer applied a default and every figure the run produced was wrong about its own support with no error either way. `Layer1Inputs::api_only(&weights)` replaces it and still takes one call.

`Layer1Report` now carries the vector it was scored under, and so does every `dr layer1 run --format json`. `bench/ablation/dimension_ablation.py` reads it instead of keeping the hand-copied duplicate it had been carrying since `D-047`.

### A `Decided` verdict is a share of the weight vector too, and `D-047` did not say so

Measured, with a test: two candidates each measured on the same two of seven dimensions, 0.70 of the scale unmeasured on both, are `Undecided` under the designed vector. Concentrating the scale onto the two dimensions they *both* scored narrows both intervals and makes the order `Decided` — with nothing new measured.

**This record first claimed a reassuring converse, and it is false.** The claim was that weight put on a dimension only the **leader** scored can never decide an order, "because unscored weight sits in the rival's ceiling by construction and the move leaves that ceiling exactly where it was". The premise is true and the conclusion does not follow from it: the rival's ceiling stays exactly where it was and the **leader's floor rises past it**. Measured (`one_sided_coverage_can_buy_a_decided_verdict`), leader scoring 0.9 on dimension 1 and 1.0 on dimension 2, rival scoring 0.1 on dimension 1 alone:

| | dimension 2 weight | leader | rival | verdict |
|---|---|---|---|---|
| spread | 0.01 | `[0.370, 0.960]` | `[0.040, 0.640]` | Undecided, overlap 0.280 |
| one-sided | 0.59 | `[0.960, 0.960]` | `[0.040, 0.640]` | **Decided**, margin 0.320 |

The rival's ceiling is 0.640 in both rows. The weight moved out of the five dimensions *neither* candidate scored, where it was credited to nobody, and into one the leader had measured, where it became floor for the leader while remaining unknown for the rival. The test that stood behind the withdrawn claim pinned a single fixture in which the two candidates shared **no** dimension at all, so nothing could have decided it, and the prose generalised that one case into a theorem.

What does hold is weaker. From the margin decomposition

```
floor(A) - ceiling(B) = Σ_shared (s_A - s_B)·w
                      + Σ_{A only} (s_A - 1)·w
                      - Σ_{B only} s_B·w
                      - Σ_neither w
```

only a **shared** dimension's coefficient can be positive, so a `Decided` verdict always requires a shared-dimension surplus — and with no shared dimension no vector decides the order. But a leader-only dimension's coefficient is `(s_A - 1) ≥ -1`, strictly greater than a never-measured dimension's `-1`, so moving weight from "neither scored" to "leader only" strictly raises the margin. Both halves are now tested: `a_decided_verdict_always_requires_a_shared_dimension_surplus` and the counterexample above.

So one-sided coverage **can** buy a finding, and so can *choosing to care only about what everyone happened to measure*. `D-047`'s partial order is a statement about the evidence **and** the scale, and "decided against 24 of 25" must be quoted with its vector exactly as 0.653 must.

That rule applies to this system's own output first, and the first version of this work did not apply it there: `Layer1Report` and the evidence store carried the vector while the `TOP RANK` line in the **table** — the report a person actually reads, and the only place the verdict is stated in words — printed `Decided` and named no scale. It does now, and says in the same sentence that a different vector can withdraw the verdict with nothing remeasured. The table header names the vector every `SCORE` column is a share of. The five pre-existing "decided against 24 of 25" sentences in `CLAUDE.md`, `D-047`, `D-071`, `OQ-12` and `ARCHITECTURE.md` §9 are annotated rather than rewritten.

### What the labeled set supports, counted the way `D-019` says to count

The unit that can move a weight is not an entry and not a label. It is an **informative ranking**: a named correct paralog with at least one rival. `labels` names a *drug*, and a drug label says nothing about which target the drug should have been reached through, so it cannot constrain a dimension weight at all.

`bench/labeled_set.yaml` gains a `paralog_answer` field. Two answers are **recorded with a source** anywhere in this repository and both are now in it — which is not the same as two existing. Others are asserted here without one: `CLAUDE.md` calls UTRN the textbook paralog for dystrophin, which is BM-M001 in a field of 36, so part of the gap below is curating answers we already believe rather than answers nobody has. `dr rank support`, over Layer 1 reports run on cache date 2026-11-16 with `--structures` and `--redundancy`:

| | `labeled_set.yaml` | `labeled_set_matrix.yaml` |
|---|---|---|
| entries | 2 | 32 |
| no paralog answer | 0 | **32** |
| answer, field of one | **1** (ADSS1 → ADSS2) | 0 |
| **informative** | **1** (CDKL5 → CDKL2, 25 rivals) | **0** |
| pairwise constraints | 25 | 0 |

ADSS1 is counted apart rather than counted: Ensembl Compara returns exactly one human paralog, so ADSS2 is first in a field of one and every weight vector ranks it the same way. Counting it would overstate support by 100%, which is `D-019` in miniature.

**The bar is 12** — one informative ranking per free parameter (seven weights minus the sum-to-one constraint, so six) to fit, and a disjoint held-out set of the same size, because `ARCHITECTURE.md` §9 lists held-out validation as a Phase 3 item in its own right and a fitted vector with no held-out loss is not a result. (This record first attributed the doubling to "§7's rule"; §7 covers positives, negatives, the baseline arms and the clinical anchor and states no held-out rule. The factor of two is ours, set here.) That bar is a floor and not a sufficiency guarantee: clearing it would not make a fit over twelve rankings trustworthy, it would make one arithmetically possible. **We have one.**

**Circularity — an answer cited to a paper that also scores one of the seven dimensions — is measured from the report, and one of the two answers is circular, not both.** This started as a hand-set `shares_a_source_with_a_dimension` boolean in the YAML, read straight through by `dr rank support` and printed as though it were a measurement. Nothing checked it against the `Layer1Report` whose dimension provenances would have falsified it, and this record called that flag "not a formality" while it was the only claim here that nothing verified. It was wrong on BM-001. Measured:

- **BM-002 (CDKL5 → CDKL2) is circular, and through two dimensions rather than one.** PMID 38326557 is the provenance of `substrate_overlap` 0.900 **and** `published_compensation` 0.850 — 0.30 of the designed scale, not 0.15 — of which `D-047` records `substrate_overlap` as the load-bearing one. A fit on this entry fits its own label through the heavier of the two.
- **BM-001 (ADSS1 → ADSS2) is not circular, and its citation was wrong.** PMID 36058289 appears in **no** file under `crates/layer1/src` and in none of ADSS2's seven dimension records; ADSS2's `published_compensation` cites PMID 41117143. Cheng 2022 feeds `CURATED_LITERATURE_MEASUREMENTS`, which is Layer **2**'s Slot 2 and not a ranked dimension. Worse, the entry cited it at `primary` tier for a compensation claim the paper does not make: it measures metformin raising **rat** Adss in fructose-fed rat skeletal muscle, with no ADSS1-deficient context, and this repository's own ADSS1 summary records Kim 2026 finding Adss2 **not** upregulated in Adss1-KO tissue and calls ADSS2 compensation a proposed hypothesis. That is `D-057`'s class. The entry now cites the HGNC/Compara isoform pair at `database` tier, which is what actually makes ADSS2 the answer — and is dimension 1's own source.

`dr rank support` now names the shared dimensions, and reports an answer checked and found independent apart from one never checked, on `D-023`'s rule. The YAML flag is gone; do not re-add it.

### The fitter is real, and every path into it is refused

`dr rank fit` exists and works — the unit tests have it recover, from synthetic rankings, a weight the designed vector gets wrong, and reproduce the same vector across runs. On this repository's labeled sets it never runs:

```
FIT REFUSED  [insufficient_labels]
  1 informative ranking(s) for 6 free parameters; a fit needs 12 (6 to train
  and 6 held out), so 11 more
```

**Seven refusals, all typed, and no `--force`.** Insufficient labels; rankings drawn from two labeled sets (`D-019`: the two sets measure different things and are deliberately not merged); rankings mixing arms; a fit on the curated arm (`D-044`: it would train against the measurements the pipeline exists to find); an answer index out of range; **no comparable pairs**; and **no improvement**. There is deliberately none for "the held-out half is empty": `Splits` is obtainable only from `split`, whose bar is twice the free-parameter count, so that state cannot occur and a refusal for it would be a dead branch. A warning instead of a refusal would be the twelfth instance of `CLAUDE.md`'s own failure class — the vector would still be returned, still serialize, still load through `--weights` a week later with the warning long gone.

The last three were added after an adversarial review of this commit found each of them reachable, and each producing something that read like a fit and was not one:

- **No improvement.** Nothing compared the fitted vector's held-out loss to the designed vector's before returning `Ok`. Measured on a constructed labeled set: held-out loss **1.0000 against the designed vector's 0.5000**, every held-out pair wrong where the designed weights got half of them right, the whole scale collapsed onto one dimension, and `coverage_fitting` **+0.0000** — the one diagnostic this module advertises, silent on it. `dr rank fit` printed both losses side by side, which is not enough, because `--out` wrote the vector either way and `FitProvenance` did not carry the designed baseline: the file a `--weights` run loads a week later was the printed line minus its comparison. A vector that moved weight must now beat what it replaces, and the provenance carries both designed losses.
- **No comparable pairs.** `loss` skips a pair when either candidate has no point estimate, and returned a flat `0.0` when nothing was comparable. Twelve rankings of entirely unscored candidates clear the sufficiency bar — twelve informative rankings, each with a rival — and produced train loss 0, held-out loss 0, nothing moved: **a perfect held-out score over zero comparisons**, which `WeightVector::label` then published as "the figure to quote". That is `D-023` inside the module that cites it. `loss` now returns its pair count with the fraction, `FitProvenance` carries `train_pairs` and `held_out_pairs`, and the label prints the loss over the pairs it is over. The partial case was the worse one because it was quiet rather than extreme: six scorable rankings mixed with six unscorable ones reported "6 train / 6 held-out rankings" for a figure computed over about three a side — `D-019`'s population error, the label naming a population the figure is not over.
- **An out-of-range answer index.** `LabeledRanking`'s fields are public and a doc comment asserted that the index "is always in range by construction"; `fit` then indexed it unchecked and panicked. `split` checks it.

Held-out validation is structural rather than conventional: `TrainSplit` and `HeldOut` are distinct types with no conversion between them, `fit` takes the first and scores on the second, and the split is seeded and reproducible. **Distinct types were not sufficient and `Splits`'s fields are now private.** No conversion was needed to defeat them: with public fields, `Splits { held_out: b.held_out, ..a }` crosses one split's training half with a different split's held-out half — about half of which it trained on — and `fit` reports a clean held-out loss over it. The same expression also walked past `MixedArms` and `MixedLabeledSets`, which `fit` read from the `..a` side only. Disjointness is a property of how two halves were produced together, so the constructor has to own it.

Two things the fitter reports that a loss alone would not. `designed_train_loss` and `designed_held_out_loss`, so a fit's value is stated as a difference rather than as a number with no comparison. And `coverage_fitting` = `sum((fitted − designed) × (P(scored | answer) − P(scored | rival)))`: positive means the fit moved the scale toward dimensions the correct answers were likelier to have measured, which lowers rank loss by exploiting who was looked at hardest rather than by learning which dimension matters. Both now travel **inside** `FitProvenance` and print on the label, which carried neither: a run under `--weights fitted.json` said `held-out loss 0.4000` with nothing saying whether designed scored 0.2 or 0.9 and nothing saying how much of the fit was coverage.

**A weight of 0.0 is refused** (`dr_rank::MIN_WEIGHT`). `composite_under` accumulates scored *weight*, so a candidate whose only scored dimension carried zero weight returned `NothingMeasured` and Layer 1 dropped it with the reason "no dimension scored, so there is no composite and no Slot 1 claim" — the opposite of what happened, for a candidate that had measured something. The descent did produce exact zeros, and the CLI accepted such a file. That is `D-023` with the sign reversed: a dimension that cannot move a composite is an unscored dimension wearing a score. Seven dimensions means seven; a vector that wants six is a different composite and every figure in `D-030`/`D-044`/`D-047` would need re-deriving.

The descent minimises a hinge on the ranking margin and **reports** pairwise 0/1 rank loss. Those differ deliberately: 0/1 loss is flat until a weight transfer flips an order, so a greedy descent on it stops at the first step that flips nothing and hands back the designed vector as "the fit". A fit whose hinge improved while its reported loss did not is a fit that changed nothing, which is what the reported figure should say.

### `--no-curated` does not reach Layer 1, so a paralog ranking has no arm

Measured: no file under `crates/layer1/src` mentions `CuratedEvidence`, and a source-scanning test now holds that. `D-044`'s blinding withholds the hand-entered anchor measurements that Layer 2 and Layer 3 consume; the seven paralog dimensions score identically in both arms. So a Layer 1 report cannot say which arm produced it, and `dr rank support` records `Arm::NotRecorded` rather than claiming `Blinded` — `D-023`'s rule, that a property nothing measured is not a property.

`Arm::NotRecorded` is honest there and dishonest in the evidence store, where `--no-curated` *is* known, so `begin_run` refuses it.

### Provenance hardening: the store schema is version 2

Version 1 recorded the arm and the weight vector in exactly one place — inside `command`, as free text. The question this repository asks of every figure it quotes, *which arm and on what scale*, could be answered about a stored run only by parsing a command line, and a store holding both arms answered a candidate query by silently mixing them. `runs.arm` and `runs.weights` are columns now, and `dr store runs` prints both.

A version 1 store is **refused, not migrated**: filling the columns in from the command string would be inferring a provenance rather than reading one.

### Access control: the instrument, not the control

`cases/cdkl5_n1.yaml` is a real N=1 patient — sex, age at onset, nine HPO accessions, seven failed antiepileptics. `Layer3Report` embeds the whole `CaseInput`, the store records the report verbatim, and the store is one file: it is the artifact someone would hand to a collaborator. Nothing in this system has ever said so at the point where the file is about to be shared.

`dr store disclosure` says it, in field names and counts and never values:

```
  case report 1    run 1   adss1                  3 HPO, 0 prior treatment(s), 0 medication(s)  fields: variant_hgvs
      diagnosis (present on every readable report): gene_symbol, disease_name, disease_id, consequence, zygosity
  1 of 1 case report(s) hold personal detail beyond the diagnosis.
  1 of 1 name a gene and a disease, which for a single rare-disease case is identifying on its own.
```

A case report with no readable report says "unexamined", never "empty" (`D-023` at the disclosure boundary).

**The headline count was vacuous as first written, and that was the worst defect in this commit**, because it is the line a person reads immediately before sharing a file of patient data. `holds_personal_detail()` tested five fields, two of which — `consequence` and `zygosity` — are **not** `Option` on `CaseInput` and so are present on every readable report. The predicate was therefore identically `case_recorded`: it answered "is this report readable", not "does this hold anything about a person", and on a `bench run --live --store` it would have printed "16 of 16 case report(s) hold personal detail about a patient" for sixteen cases `CLAUDE.md` describes as representative and not real patients. The commit's own test asserted `1 of 1` with a comment crediting the ADSS1 case's three HPO accessions and its variant, and could not have distinguished those from `zygosity` alone.

Two populations now, because they answer two different questions. `personal_fields` holds only fields that are optional on `CaseInput`, so an absence is a fact about the case, and it is what the predicate keys on. `diagnosis_fields` holds the four required ones plus `disease_id`, reported and never counted — a predicate including them cannot tell two rows apart. The second line exists because "no personal detail" must not be read as "safe to share": a gene plus a rare disease plus one case is a person, and the first version of this instrument omitted the gene and the disease entirely while counting `zygosity`.

It deliberately does not redact, filter or gate. **Who may read a store is `OQ-32`**, and it needs the Foundation's requirement before it is built: `D-001` scopes this to an internal research tool with no review workflow and no access control, `OQ-3` already establishes that the team asks the Foundation before handling their data, and building a control to a guessed requirement is the product `CLAUDE.md` says not to build. What is built here is the half that is unambiguously right now — turning a check nobody ran into a check whose outcome reaches the reader.

### Found on the way: `main` did not compile

`origin/main` at `c63f697` fails `cargo build -p dr-store`. Dependabot `#40` bumped `sqlx` 0.8.6 → 0.9.0, which requires every constructed query to be audited (`SqlSafeStr` / `AssertSqlSafe`), and `dr-store` has four. All four interpolate only this crate's own `const` SQL fragments and a generated `?, ?, ?` placeholder list; every caller-supplied value was already bound. They are wrapped with the audit note the API asks for, and a test sends hostile accession and compound strings through both query paths and checks the store still answers.

**That test passed vacuously on the one site the audit is actually about.** `by_gene` resolves its input against `gene_names` first and returns early when nothing matches, so a hostile string never reached the `format!` that builds the `?, ?, ?` list — the only one of the four whose interpolated text is not a `const` of its own file. `a_hostile_gene_name_that_resolves_still_only_ever_binds` records a candidate whose target *symbol* is the payload, so the lookup resolves, the placeholder list is built, the value travels bound, and the table the payload tries to drop still answers afterwards. The audit's conclusion was right; the evidence for it was not.

### What would change this

A thirteenth informative ranking. That means paralog answers for eleven more disease genes, each read from a named source, each in a field of more than one — ~~and `D-019`'s route is not available, because no resource publishes "the paralog that compensates for gene X" the way ClinVar publishes a variant.~~ **That clause is withdrawn (`D-073`, 2026-11-19): published paralog-buffering benchmarks do publish exactly that, and the sentence was written without anybody checking whether they existed.** What is true is narrower. Their readout is proliferation in cancer lines, so what they publish is a **fitness-context** answer (`D-024`) — a vector fitted on them is a fitness-context vector and must print as one, with dimension 7 held out because it loads a screen with the same readout. So `D-019`'s route *is* available and it is not free: it closes the count of twelve without closing the question of what those twelve are about. Hand-curation remains the only route to a *neuronal* label set, this is still the binding constraint on Phase 3's first item, and `dr rank support` is how to tell when it is done.

Nothing here changes a gate, a score or an emission. Same cache date, same arm, every existing figure reproduces: the CDKL5 anchor still ranks CDKL2 #1 at 0.653, contested by CDKL1 alone, and run B of the ablation still puts CDKL1 0.584 over CDKL2 0.542 with a 0.346 overlap.

---

## D-071 — Phase 2's build ships; its criterion has two halves, and neither is settled by an experiment

**2026-11-16 · Status: measured; criterion not met · Audits and measures `ARCHITECTURE.md` §9's Phase 2; changes no gate · Widens `OQ-9`; opens `OQ-31`**

`D-047` recorded that Phase 2's criterion "is not decidable on this instrument" and left it there. That was half the criterion. §9 asks two things and they have different answers, so the single verdict was hiding one of them.

All figures below are from one run on cache date **2026-11-16**, `main` at `4332d1d`, with both `--structures` and `--redundancy` passed (`D-028`); candidate counts are not comparable across cache dates (`D-032`).

**The build ships.** Audited against §9's list:

| §9 asks for | State |
|---|---|
| Seven dimensions actually computed | **Yes as code, not as coverage.** All seven compute from real data and `dr layer1 run` prints which. On the CDKL5 anchor only **6 of 7 score for CDKL2 and 5 of 7 for CDKL1**: `functional_redundancy` is unscored on both and `knockout_phenotype_overlap` on CDKL1. Neither gap is a missing feature, and neither is closed by this record |
| Foldseek, GTEx TPM, enAsCas12a redundancy | **Yes** — `--structures` staged **27 distinct AlphaFold models** (CDKL5 plus 26 paralogs) as 54 PDB files, two per protein; GTEx v8 TPM; `--redundancy` 35,108 pairs. Counted as models, not as directory entries, which is 55 (`D-041`) |
| "real BLASTP" | **No.** `blastp` is not installed and is not called. Dimension 1 is Ensembl Compara's protein alignment identity **plus a hand-coded +0.15 when the pair shares an HGNC gene family** (`paralog.rs:559-566`); CDKL2's emitted 0.492 is 0.342 of measured identity and 0.150 of bonus. So it is alignment-derived and not a bare sequence proxy, but calling it "a real measured alignment" overstates it, and §3.1b's objection to a weak proxy is not fully answered. See below |
| The upregulation ceiling | **Yes** (`crates/layer1/src/ceiling.rs`), reported per candidate |
| Engine K, promiscuity filter and **degree normalization** | **Partly.** The top-`k` cross-disease hub filter ships, and so does the identical-score collapse detector for degenerate embedding blocks — but that **down-weights**; there is no degree normalization in `crates/layer2/src/kg_prior.rs`. §9's second item is not built |
| Engine P | **Yes** (`crates/layer2/src/pathway.rs`) |

**Half 1 — "CDKL2 ranks top paralog on computed evidence rather than cited evidence": not decidable, and no experiment settles it.** Ablating each candidate's own cited dimensions: **CDKL1 0.584 beats CDKL2 0.542 on point estimates, their intervals overlap by 0.346, and CDKL1's lead is contested by 22 of 25.** Identical to `D-047`'s figures.

What is new is *why* it cannot be settled, which `D-047` did not state and this record first got wrong. In this arm a `primary`-tier dimension is dropped **because** it is cited, so its weight sits in the candidate's ceiling and **no measurement refills it**: CDKL2 permanently carries 0.30 of such ceiling (`substrate_overlap`, `published_compensation`) and CDKL1 carries 0.15 (`published_compensation`). Score every genuinely unscored dimension at its most favourable value — `functional_redundancy` at 1.0 for CDKL2 and 0.0 for CDKL1, `knockout_phenotype_overlap` at 0.0 for CDKL1 — and CDKL2's floor reaches 0.425 against CDKL1's ceiling of 0.529. **Short by 0.104, and the reverse order is unreachable too.** `OQ-9`'s assay alone leaves it short by 0.204.

So half 1 is not waiting on a wet lab. It is settled only by giving the currently-cited dimensions a **computed** source — a non-`primary` basis for CDKL2's `substrate_overlap` and for both candidates' `published_compensation` — at which point they stop being dropped. That is a retrieval and scoring question, not an experiment.

**Half 2 — "reaches allopurinol through Layer 1 → Layer 2 without being told which paralog": the two clauses differ, and the second differs by arm.**
- **"Without being told which paralog" is met, and structurally.** `cases/cdkl5_n1.yaml` names `CDKL5` and no paralog. Every `CDKL2` outside a `#[cfg(test)]` module in `crates/layer1/src` is a **comment** (`ceiling.rs:7`, `lib.rs:239`, `:614`, `:830`); no code path in target selection branches on the symbol. Stated narrowly on purpose: `CDKL2` *is* named in production code elsewhere — `ScreenLibrary::builtin()` (`crates/layer2/src/signature.rs:341`) and `known::cdkl2()` (`crates/core/src/gene.rs:107`) — so "nothing outside a test names it" would be false. Layer 1 ranks 26 paralogs and puts CDKL2 first on its own, **decided against 24 of 25 rivals and contested only by CDKL1**.
- **"Reaches allopurinol" is met only with the curated evidence, and the blinded picture is more specific than "absent".** Curated, Layer 2 fills Slot 2 for allopurinol → CDKL2 from `ScreenLibrary::builtin()`'s Rarebase row, which names both the compound and the paralog. Blinded (`--no-curated`), **the paralog route does not reach allopurinol**: of the 13 literature and 6 signature compounds Layer 2 surfaces for CDKL2, none is it. The blinded list is `Calcimycin, Calcium, Chlorides, Cytarabine, Decitabine, Genistein, Hydrogen Peroxide, Ionomycin, Mitomycin, Potassium Dichromate, Reactive Oxygen Species, Tyrosine, p-Methoxy-N-methylphenethylamine`.

**But allopurinol is not absent from the blinded run, and an earlier draft of this record said it was.** The same `--no-curated layer2 run` prints `[Engine P] ALLOPURINOL -> XDH | APPROVAL | Xanthine dehydrogenase inhibitor (CHEMBL1467)`, and Engine K's anchor audit prints it at #7077. Engine P reaches it blind, on the correct mechanism, through the downstream pathway rather than through the paralog. What §9 asks for is the **Layer 1 → Layer 2 paralog route**, and that route does not reach it — which is the claim, and it is narrower than the one first written. `D-046` and `D-057` explain the paralog gap: the allopurinol → CDKL2 link is in an unpublished screen and in no retrievable magnitude sentence, so no extraction route recovers it.

**A second cause, previously attributed entirely to the evidence (`OQ-31`).** Engine P's allopurinol does not appear among Layer 3's withheld candidates either, and that is **not** only an evidence gap: `crates/layer3/src/lib.rs:690` audits Engine P comparators only when the name is `OXYPURINOL` or `D-RIBOSE`. A hard-coded two-name allowlist decides what gets audited, so allopurinol's absence downstream is partly an artifact of that gate. The allowlist is also the shape invariant 7 bans — a compound recognised by its name. Not changed here, because widening it moves Layer 3's output and needs its own controlled A/B against an unchanged cache (`D-032`).

**What the settlement arithmetic actually answers.** An order is a finding only when the leader's floor clears the rival's ceiling (`D-047`), and both bounds move when an unscored dimension is scored, so "which experiment settles this" is computable. `bench/ablation/dimension_ablation.py` now prints it, **in both directions** — an experiment that can decide the order against the leader is a decisive experiment, not an uninformative one — and it prints it for two rankings, because they are different questions:
- For the **baseline** order (as scored today, cited dimensions included): scoring `knockout_phenotype_overlap` on CDKL1 alone decides it for CDKL2 only if CDKL1 scores **below 0.034**, implausible against CDKL2's own 0.125; scoring `functional_redundancy` on both — `OQ-9`'s assay — decides it for CDKL2 **iff CDKL2 is no more than 0.034 below CDKL1**. Neither can decide the order *for CDKL1*. This makes CDKL2's #1 decided against all 25 rather than 24 of 25; it is about half 2's paralog clause, **not** about half 1.
- For **the criterion's** order (half 1): every line reads "cannot be decided by this measurement", in both directions, for the reason given above.

The 0.034 figures are `D-047`'s own number re-printed from the same formula over the same quantity, not independent corroboration — the exact value is 0.0345103 and the probe rounds `<` bounds down and `>` bounds up so a printed rule is never looser than the real one. They are also **one number and its negation**, equal only because `knockout_phenotype_overlap` and `functional_redundancy` both weigh 0.10.

**`OQ-9` is widened here.** As recorded it is a paralog knockout in a neuronal model for CDKL5 → CDKL2; the arithmetic above asks for the same assay on **CDKL2 and CDKL1**, since what is undecided is the difference between them. One experiment, two genes. Note that if it arrives as a published paper, `dr_sources::paralog_redundancy` builds dimension 7 at `Provenance::primary` and the half-1 arm would **drop it**; only the screen-table route (`database` tier) survives there.

**On `functional_redundancy` being unscored.** The emitted reason on this run is `D-023`'s expression floor — in NCI-H1299 the loaded Flister screen has CDKL5 at 0.33, below the floor, so the assay could not have detected buffering. That is consistent with, and narrower than, `D-024`'s separate point that a proliferation readout is silent on neuronal function; the two apply to different screens, and `D-047`'s one-line attribution to `D-024` alone is incomplete rather than wrong.

**Not measured.** Whether a local BLASTP would place dimension 1 differently from Compara. Wiring one would change dimension 1's value for every pair, so every composite in `D-030`, `D-044` and `D-047` would have to be re-measured before those records could be quoted again. That is the honest reason to treat it as a human's call; an earlier draft argued instead that "every figure is a share of a weight vector summing to 1.0", which is `CLAUDE.md`'s argument against admitting an **eighth dimension** and does not apply to changing an existing dimension's source. The weight vector is untouched either way.

**Reverses if:** a computed (non-`primary`) source is found for `substrate_overlap` or `published_compensation`, after which half 1 becomes answerable and should be re-measured; or the Rarebase screen is published, after which half 2's blinded arm should be re-run; or `OQ-31`'s allowlist is widened, after which the blinded Layer 3 claim above must be re-measured.

---

## D-070 — Phase 1's success criterion, measured in both arms: three of its four halves are met, and the fourth is met only on compiled-in constants

**2026-11-16 · Status: measured, not met blind · Measures `ARCHITECTURE.md` §9's Phase 1 criterion; does not change any gate**

§9 asks: *"given `CDKL5` and `ADSS1` as input with no hints, the system independently surfaces Silvestre/Khanal 2024 and Cheng 2022, resolves the ADSS isoform ambiguity on its own, and emits allopurinol and metformin as four-slot-complete candidates — while scoring measurably on the labeled set against the MATRIX baseline."* It has four halves and they do not have the same answer. Measured on one cache date, 100% cached in both arms, only `--no-curated` differing.

**1. Surfacing the two papers: met, and met blind.** With every hand-entered measurement withheld, Engine L retrieves **`PMID:36058289` (Cheng 2022) for ADSS2** and **`PMID:38326557` (Silvestre 2024) for CDKL2**, from 5 and 13 literature hits respectively. Neither is compiled in as a retrieval target; both arrive through PubTator relation queries with `D-014`'s `positive_correlate` type and `D-008`'s symbol expansion. This is the half the week-one test was built around and it holds without the curated inputs.

**2. Resolving the ADSS isoform ambiguity: met curated, *not* met blind.** The emitted curated candidate carries `isoform_resolution: resolved`, by `antibody_immunogen_verified` — ABclonal A6516 → residues 1–280 of `NP_001117.2` → `P30520` → ADSS2 `NCBIGene:159`. Blind, the same pair reports **`unresolved`**: *"Matched via pre-rename/alias symbol ADSS (NCBIGene:159); requires Layer 3 isoform resolution"*. So the pipeline **detects** the ambiguity on its own and **resolves** it only from the antibody detail, which `D-057` traced to this project's own summary document rather than to the paper. The honest statement is that the ambiguity is flagged independently and closed by a hand-entered constant.

**3. Emitting both anchors four-slot-complete: met curated, not met blind.** Curated: metformin → ADSS2 and allopurinol → CDKL2 both emit, allopurinol at **rank 1**. Blind: both anchors abstain `AllWithheld`, 0 emissions, and Slot 2 is the empty slot. This reproduces `D-044` exactly and is explained by `D-046` and `D-057`: neither anchor's magnitude is in any retrievable text, so `OQ-13` cannot recover them and **re-reading the PDFs is the only route** (`OQ-24`).

**4. Scoring measurably against MATRIX: measurable, and not yet differentiating.** Both arms score and the instrument works; `differentiating_pairs` is **empty in both**. `OQ-5` is unchanged.

**What this settles.** Phase 1's *build* is complete — every §8 row ships, the last one in `D-069`. Its *criterion* is met on a pipeline holding two of its own answers, and three of four halves survive blinding. **Do not quote "Phase 1 met its criterion" without naming the arm**, which is `D-044`'s rule applied to the criterion itself.

**Not measured.** Whether a re-read of the two anchor PDFs (`OQ-24`) would close half 3 blind; that is a human task and nothing here predicts its outcome.

**Reverses if:** `OQ-24`'s re-read supplies both magnitudes with their conditions, after which half 3 and half 2 should be re-measured blind before anyone says the criterion is met.

---

## D-069 — The evidence store is built: derived records, queryable by citation, gene and compound

**2026-11-16 · Status: active, off by default · Closes `OQ-7`; builds `ARCHITECTURE.md` §8's last unbuilt Phase 1 row**

`D-021` deferred the evidence store rather than dropping it, and recorded why the deferral would expire: the `(source, query, date)` cache holds **raw responses**, so nothing could answer a question asked *of past runs* — "which candidates rested on this PMID", "what did we emit for this gene before the scorer changed". `crates/store` answers those.

**What it is.** One SQLite file (`sqlx`, as §8 specified), written by `--store <path>` on `layer3 run` and `bench run --live`, read by `dr store`. Per case report it records the whole `Layer3Report` as JSON, one row per candidate (emitted and withheld, with compound and target accessions, regulatory status and all four slot states), and one row per citation.

**It is a sink, and that is structural.** Nothing the pipeline scores is ever read back from it, so a store cannot change what a run emits. It is not provenance either — `Provenance` on each claim and invariant 4's cache remain that (`D-051`). It is an index over what runs have already decided.

**Queries.** `dr store runs`, `pmid`, `gene`, `compound`, `report <id>`, each in table, CSV or JSON.

**Three states are kept apart, for `D-023`'s reason:**
- **a query never creates a store.** `open_existing` refuses a path that is not a file, because an auto-created empty store answers "nothing recorded" to a mistyped path — a claim about our input dressed as a finding;
- **a run says whether it is recording.** The stderr line prints either way, so "nothing was recorded" and "the run was not asked to record" never look alike;
- **a run that stopped part-way has no finish time**, and a case that failed is recorded as a failed case rather than omitted. A store that silently dropped them would read as complete.

**A gene is found by every name it has carried** (invariant 3). `gene_names` records each recorded gene's current symbol and its prior symbols, so `dr store gene ADSS` finds `NCBIGene:159` and **says the match came through a retired symbol**. A store keyed on today's symbol would answer "nothing" to a query in a pre-2021 paper's terms, which is the exact failure `D-008` and `D-014` were opened for. Measured on the recorded anchors: `ADSS` resolves and returns ADSS2's candidates.

**A PMID query is complete for emitted candidates and partial for withheld ones**, and the report says so. `VerifiedCandidate` carries its four slots' evidence; `WithheldCandidate` does not carry slot evidence at all, so its only citations are its counter-evidence. Quoting a PMID count as "everything that used this paper" would overstate it, so the table output prints the caveat whenever no emitted candidate is in the answer.

**A write that fails fails the command.** A run asked to record that silently did not would leave a store that looks complete, which is the reporting failure class `D-035` and `D-050` record.

**Measured** (2026-11-16, both anchor arms recorded into one store, 100% cached, so the two arms differ only by `--no-curated`):

| | curated | `--no-curated` |
|---|---|---|
| Candidates recorded | 2 emitted, 47 withheld | 0 emitted, 48 withheld |
| `store pmid 36058289` | 4 citations: Slot 2, Slot 3 and counter-evidence on the emitted metformin → ADSS2, plus the withheld arm's counter-evidence | the withheld record only |
| `store pmid 38326557` | Slot 1 and counter-evidence on the emitted allopurinol → CDKL2 | — |
| `store gene ADSS` | resolves to `NCBIGene:159`, flagged as a retired symbol | same |

**Two defects found by reviewing this change against its own claims, both fixed here.**
- **A gene query returned a candidate once per accession it matched.** When one symbol is carried by two recorded genes and a candidate satisfies both — its case's disease gene is one, its target the other — the per-accession loop collected it twice: **16 recorded candidates came back as 27 rows**. A store whose purpose is answering "what rested on this" by a count that double-counts is `D-019`'s population error again, and it reads as a finding rather than a defect. One query with `IN` replaces the loop. Deduplicating by the selected columns would have been wrong in the other direction: **two distinct records for the same pair in one case are real** (Engine S records one per signature), so row identity is what must survive. Measured after the fix: unchanged on the real anchors, 22 rows either way.
- **A citation was indexed by any `pmid` found anywhere in its serialised provenance.** `pmid_of` now matches `Provenance` exhaustively and indexes **only `Primary`**, because "the paper this claim came from" and "a PMID appearing inside this record" are different claims — a variant citing a *contradicting* paper would have been indexed as though the claim rested on it. `Database` is not a paper even when its accession looks like a PMID (PubTator's is the query URL, and a lookup is not a reading). The match has no catch-all arm, so **adding a `Provenance` variant stops this compiling** and forces the decision, which is `D-023`'s rule as a type rather than a comment.

**Merging `D-067`/`D-068` decided one question this record left open, and the type asked it.** `pmid_of` matches `Provenance` exhaustively with no catch-all, so `FigureReading` stopped the crate compiling rather than inheriting a guess. It **is** indexed, by the paper its `FigureLocus` names: the number was read off that paper's figure, so a candidate resting on it did rest on the paper, and omitting it would understate what the paper carried. Indexing is not promotion -- the tier stays `FigureReading` (invariant 2) and the `tier` column keeps the two apart for a reader.

**Not built.** No cohort queries (`OQ-3`), no cross-run diff command, and no migration path — a store written by a later schema is **refused**, not upgraded, because a column this build does not know would be dropped from every answer without saying so. The schema version is `PRAGMA user_version`.

**Reverses if:** the store is wanted inside a run rather than after it. It is a sink by construction and making it an input is a different decision, which would have to say what invariant 4 then means.

---

## D-068 — A number read off a figure is its own tier, and counts only once a hand-read gold set measures the reader

**2026-11-14 · Status: built, off by default, unmeasured · Builds `D-058` step 4; opens `OQ-30`**

`D-058` decided that numbers appearing only in figures count automatically at a lower trust tier, and that the tier's trust is measured on a hand-read figure gold set first. This builds the tier, the reader, the gate and the scorer. **No figure reading fills Slot 2 today**, because the gold set is empty and its rows are a human's to read (`OQ-30`).

**The tier.** `Provenance::FigureReading` carries a `FigureLocus`: the paper (PMID and PMCID, or the free copy's URL and version), the figure and panel, the image URL after redirects, and the image's SHA-256. `EvidenceTier::FigureReading` sits above `Inferred` and below `Computed`, because nothing but the model's reading supports the number: the paper is real and the image is identified, but no text states the value. Like `Inferred` it has no transition to `Primary`. `crates/core/tests/a_figure_reading_never_becomes_a_stated_number.rs` scans for a `From` conversion into `Provenance` and for a `Primary` built in either figure module. Layer 3 tags it `SourceType::ModelReadFigure`. The tier travels on the provenance into the report and the source tags; no scorer weighs Slot 2 by tier today, so "travels into the score" means it is visible on every fill, not that it is down-weighted. Tier numbers shifted by one (`Computed` 1→2 and so on); they serialise by name, and nothing reads the number.

**The reader** (`dr_sources::figures`). PubTator's export names each caption's image in BioC's `file` infon, now kept as `BiocPassage::figure`. PMC serves it at `https://pmc.ncbi.nlm.nih.gov/articles/instance/<digits>/bin/<file>`, which redirects to NCBI's CDN. That pattern was checked by one `HEAD` request on 2026-11-14 (PMC10689064: 301, then 200 `image/jpeg`); Europe PMC's `/articles/<PMCID>/bin/` answered 403. For a free-copy PDF (`D-064`), the legend's page is found in the PDF's own text (`pdftotext` without `-nopgbrk`) and rendered with `pdftoppm`, so the model sees the page. Images are cached base64 under `(figure-image, URL, date)` with their hash, and a cached image whose bytes no longer match is not served. The model is asked through the Messages API with the image, the legend and the pair. Its schema names the panel and the roles before the number, copies the axis label, and reports the control and treated values it read and whether it read them off a printed label or against the axis. The reading is cached by the whole request body, image included (invariant 4). `RawFigureReading` is a reading, not evidence, as `RawProposal` is.

**Verification** (`dr_layer2::figure::verify_figure`). Three checks are against the article: the legend's own mentions name the compound (by MeSH id) and the gene (by `GeneVocabulary`), and the legend describes the panel the model read. The rest is the model's word, for `D-041`'s reasons: roles, a compound agent, the gene's product, a change rather than a residual level, a stated direction and a system. One extra check is arithmetic on the model's own answer: the magnitude must be the ratio of the two values it read, to within 5% (`ROUNDING_TOLERANCE`), and the direction must agree with them. A fold below 1 becomes its inverse with direction `Down`.

**The gate.** `FigureTrust` is a state, `Unmeasured` or `Measured { score, bar }`, and a required part of `FigureRoute::On`, so it cannot be defaulted away (`D-028`). It admits only when the score's precision clears `PrecisionBar`. The bar's two halves, a minimum precision and a minimum number of proposed gold rows, have **no default**: the bar is `D-058` step 5's policy choice and the team's. A score is refused when it was measured for a different reader (a fingerprint of the model, the prompt and the schema) or model. Only `AdmittedFigureReading::to_measured_effect` turns a figure reading into a `MeasuredEffect`, and Engine L uses one only when neither a curated measurement nor a text-verified reading fills the pair. The note then names the precision it was admitted under.

**The scorer** (`dr_bench::figure_gold`, `dr extract figures`). Each `bench/extract/figure_gold.yaml` row is one panel a person read. It records a fold **band** rather than a number, because reading a bar is approximate for a human too, plus the panel, direction, measurand, `read_by` and `read_on`. A reading agrees when it falls inside the band on the same panel, direction and measurand. Precision is agreed over proposed. `--write-trust` writes the score for `--figure-trust`, and refuses when the set is empty or any row was not read. The shipped file has no rows.

**Flags.** `--figures` under `--extract`. `--figure-trust <file>` requires `--figure-bar` and `--figure-min-proposed`. Without them the route reports readings on `ExtractionFunnel::figures` (legends about the pair, images read, read, unread, verified, admitted, refusals by rule) and fills nothing.

**Not verified.** Nothing ran live: no image was downloaded and no model call made, so the prompt is untested on a real figure. All tests use synthetic fixtures over a seeded cache or a stand-in `pdftoppm`. The PMC URL pattern rests on one `HEAD` request. Panel detection is a heuristic over legend text: `(A)`, `(A, B)`, `(C–E)`, and `A)`, `A.` or `A:` opening a sentence. Figures in a JATS free copy are not read. A free-copy PDF is downloaded a second time, because `D-064` caches its text and not its bytes.

**Reverses if:** a scored gold set shows the reader below any bar the team would accept. The tier then stays built and unadmitted.

---

## D-067 — A tumour-line L1000 hit fills Slot 3 at its measured transfer weight, only above a threshold the run sets

**2026-11-14 · Status: active; threshold not set by default · Builds `D-058` steps 1 and 5's machinery from `D-063`'s weights; gives Slot 3 a failed state, which `D-065` said it did not have**

`D-058` lets cancer-line L1000 evidence count toward a brain or muscle case at a weight measured from data, with a threshold separating an emitted candidate from a `proposed_screens` entry. `D-063` measured the weights. Nothing used them, so a tumour-line hit still could not fill Slot 3. This builds the route. The threshold stays the team's.

**What a hit must be to carry a weight.** Exactly what `D-063` measured, or it is not weighted:
- a **landmark** gene (`lm=1`); `D-063` did not measure inferred-tier genes, so CDKL2, ADSS2 and every other `bing` target carry no weight;
- in a **tumour line**, read from GEO `cell_info`'s `sample_type == "tumor"` (`--l1000-cell-info`, the same file the probe used; 70 of 98 listed lines), never from the line's name;
- in that signature's **extreme 5%** in the route's direction, from the gene's rank fetched with SigCom `fetch/rank` (one extra request per target, only when a weight could apply);
- for a **brain or skeletal-muscle** case.

A second tumour line putting the gene in the same 5% for the same drug at the same dose and time selects the two-line weight.

| Case tissue | One tumour line | Two agreeing | Measured in |
|---|---|---|---|
| Brain | 0.020 [0.014, 0.026] | 0.053 | NEU |
| Skeletal muscle | 0.035 [0.022, 0.046] | 0.089 | the lower of SKB and SKL |

Every hit that fails a condition reports which one (`TransferGap`), so "no weight" is never confused with "weight zero".

**How the weight enters Slot 3.** A weighted hit's Slot 3 evidence has `Inferred` provenance, since the claim is reasoned from another tissue, and its confidence is the weight. `TransferPolicy` decides:
- **no `--transfer-threshold` (the default):** no transfer fills Slot 3. The slot is `FilledButFailed { TransferThresholdNotSet }` and the drug becomes a transfer lead on the target's proposed screen;
- **a threshold:** a weight at or above it fills Slot 3 and the emitted candidate carries `TissueBasis::Transferred`, naming the tumour lines and the weight, and the report prints it; below it, `FilledButFailed { TransferBelowThreshold }` and a lead.

A Slot 3 measured in the case's own tissue is never replaced by a transfer. Leads are approved drugs only, one per drug and target, and none for a pair emitted on other evidence. The tally counts refused transfers apart from other Slot 3 states.

**Slot 3 now has a failed state.** `D-065` decided a failed replication leaves Slot 3 unfilled and recorded that Slots 2 and 4 were the only slots that could fail. That still holds for replication. A refused transfer is different: the evidence is in hand at a measured weight, and the policy, not the data, turned it away, which is `D-037`'s definition of a failure.

**An Engine L candidate takes Slot 3 from Engine S's evidence for the same pair.** A tumour-line hit has no amount, and `D-066` closed `OQ-16`, so it can never fill Slot 2 itself; a transfer alone moves emissions from 0 to 0. When a paper's own system does not answer Slot 3, the candidate now takes the best Engine S Slot 3 for the same drug on the same target: a fill in the case's tissue first, then the heavier transfer. This is `D-065`'s rule that evidence about a pair counts for every engine's candidate of it.

**Measured** (controlled A/B, 2026-11-14, one cache date, the same `--ema` and `--redundancy`; arm A `main` at a3d1640, arm B this change with `--l1000-cell-info` and no threshold, arm C arm B plus `--transfer-threshold 0.020`, which admits every measured weight):
- **No headline metric moves in any arm.** The anchor reports are identical across all three arms. On the generated set, recall, negatives (19 rejected, 0 false positives), abstention (16 of 16) and emissions (0) are identical, and 31 of 32 entry reports are identical between A and B apart from the new tally field.
- **46 distinct tumour-line hits reach a Slot 3 decision, across 11 entries, and 2 carry a weight.** 41 are on `bing` genes, which `D-063` did not measure. 2 are on lines GSE92742's register does not list (TMD8 and NCIH1573, both from SigCom's later release), and 1 is on NPC, which the register lists as primary. No hit was refused for falling outside the 5% tail.
- **Both weighted hits are on BM-M032 (PLA2G6, brain), in MCF7, one tumour line, at 0.020.** They are BMS-833923 → NFKBIA, which is not approved, and pivmecillinam → NFKBIB, which is. Arm B makes pivmecillinam the one eligible Slot 3 failure (`TransferThresholdNotSet`) and the one transfer lead. Arm C fills Slot 3 for both. Pivmecillinam still has no Slot 2 fill and fails Slot 4, so nothing is emitted. Its hit has FDR 0.972, and that number reaches no gate (`OQ-27`).
- **Eligible Slot 3 tally.** A has 507 of 507 unfilled. B has 506 unfilled and 1 failed. C has 506 unfilled and 0 failed.
- **Traffic.** Arm B ran first and fetched live: 5,962 of 7,271 requests on the generated set and 379 of 388 on the anchors. Arms A and C replayed all of B's cache, so all three arms read the same data. B and C make 7,271 requests on the generated set against A's 7,269; the 2 extra are the rank fetches.

A transfer at the lowest measured weight therefore changes Slot 3 for one approved drug in 507. While Slot 2 blocks every eligible candidate, no threshold changes what is emitted.

**Not decided here.** The threshold (`D-058` step 5). Nothing in this record recommends a value.

**Not measured.** Weights for inferred-tier genes; weights for the compounds Engine S actually selects rather than all compounds (`D-063`'s reversal condition); weights for lines outside GSE92742's register; 2 of the 46 hits are on such lines and carry no weight (`NotListed`).

**Reverses if:** `D-063`'s weights are re-measured on inferred-tier genes or on strong hits and differ materially, which changes the table; or the team sets a threshold, which changes the default only for runs that pass it.

---

## D-066 — L1000's only fold change does not replicate well enough to fill Slot 2 in neurons, progenitors or myoblasts

**2026-11-08 · Status: measured; not built by human decision 2026-11-13; closes `OQ-16` · Human go-ahead for the range-read route and the metadata fetch**

`D-058` step 2 needs a real per-gene amount from L1000, so one signature could fill Slot 2 and Slot 3 together. The only L1000 data holding an amount is **level 3**: quantile-normalised log2 expression per well. Level 4 is a z-score against the plate and level 5 a consensus z-score, so neither is an amount. Fold change here is a treated well minus the median of the same plate's `ctl_vehicle` wells. `bench/calibration/l1000_level3_fold_change.py` (throwaway probe; writes nothing to `.dr-cache`) measures whether that number replicates.

**The route works mechanically.**
- The LINCS 2020 level-3 files on Broad's public S3 are 89 GB (treated, float32) and 18.6 GB (controls, float64).
- Both are uncompressed HDF5 with a contiguous matrix of one row per sample, and every plate's samples are adjacent. A plate is therefore one HTTP range request and can be cached as `(l1000-level3, plate id, date)`.
- All NEU, NPC, SKB and SKL plates are 114 treated and 165 control plates, **2.31 GB**.
- `instinfo_beta.txt` (675 MB) is the only file that says which compound, dose and time a well holds.
- geneinfo files ADSS2 under its pre-2021 symbol `ADSS` (Entrez 159), which is invariant 3's trap.

**Neither anchor can come from here.** Allopurinol is profiled in none of the four tissues. Metformin is profiled in NEU and NPC only, at 10 µM, and every NEU metformin well fails Broad's QC.

**Broad's own QC passes few neuron wells:** NEU 1,086 of 10,875 (10.0%), SKB 48.6%, NPC 73.1%, SKL 95.6%. Restricting to passing wells does not improve replicate agreement in any tissue.

**The number does not replicate.** Each comparison has a null that pairs a well with a different compound, same tissue and time, on another plate. For US-approved drugs on at least four plates, the mean of two wells is compared with the mean of two others, counting genes the first pair moves at least 2-fold:

| Tissue | Conditions | Same sign, replicate / null | Holds at half the size | Median disagreement (log2) |
|---|---|---|---|---|
| NEU | 43 | 0.634 / 0.521 | 0.360 / 0.228 | 1.28 |
| NPC | 237 | 0.626 / 0.558 | 0.346 / 0.257 | 1.26 |
| SKB | 76 | 0.645 / 0.520 | 0.368 / 0.244 | 1.28 |
| SKL | 14 | 0.852 / 0.529 | 0.705 / 0.184 | 0.53 |

These are landmark-gene figures; best-inferred genes, which include CDKL2 and ADSS2, are within 0.04 of them.

- **A single well is worse:** 54–70% same sign against a null near 50%, and the median disagreement is 1.1–1.7 log2 for a 2-fold move.
- **Muscle is the exception only in population.** SKL's conditions on four or more plates are almost all one dose series of anticancer kinase and PARP inhibitors, led by dasatinib and olaparib. Potent compounds replicate; that population is not the repurposing candidates.
- **A median disagreement of 1.26–1.28 log2 is a factor of about 2.4** between two halves of the same experiment. That is wider than the 2.53x the CDKL5 anchor rests on (1.34 log2).

**The positive control is weak.** Dexamethasone induces TSC22D3 (GILZ), FKBP5 and PER1 in most cells. Here it does not move them consistently in neurons: 3, 4 and 4 of 8 wells up. In progenitors FKBP5 rises in 13 of 17 wells (mean +0.41 log2) while TSC22D3 falls. In myoblasts all three rise modestly. Whether neurons express enough glucocorticoid receptor was not checked.

**What it means.** A Slot 2 fill says by how much a compound changed a gene, and a replicate of the same experiment disagrees with this number by about 2.4-fold at the median. So the recommendation was **not to build** a Slot 2 route on level 3 for NEU, NPC or SKB, and on 2026-11-13 the human decided not to build one. SKL could carry an amount only for potent compounds, which are not the candidates this project emits. A level-3 direction adds nothing Slot 3 does not already get from `D-062`'s replication rule over level 5. Slot 2 for brain and muscle cases therefore stays with the literature (`OQ-13`), hand-read papers (`OQ-24`) and direct screens. Whether to build anyway is the human's decision.

**Not tested.**
- Baselines other than the vehicle median, such as a robust per-plate model.
- More than one seed.
- Whether replicate plates of one condition share a batch, which would make these figures optimistic rather than pessimistic.

**Reverses if:** a different baseline raises approved-drug agreement substantially, or the relevant candidates turn out to be potent compounds in SKL.

---

## D-065 — A failed replication stays unfilled, a direct screen counts as support, and the replication correction covers the whole case

**2026-11-08 · Status: active · Human decision on three questions `D-062` left open for review**

| Question | Decision |
|---|---|
| Does a tissue-matched L1000 hit that fails the replication test fail Slot 3, or leave it unfilled? | **Unfilled.** |
| Does a direct-screen measurement count as support under the majority rule? | **Yes.** |
| Does the replication correction cover all of a case's targets together? | **Yes.** |

**Unfilled.** Nothing changes in the code. Slots 2 and 4 remain the only slots with a failed state (`D-043`). The withheld record names the replication test and its numbers, so the reason is visible on the candidate. The per-slot tally cannot tell a tested-and-failed hit from an untested one or from a hit outside the target tissue, and that is accepted.

**A direct screen counts as support, as built.** A Slot 2-quality measurement from a direct screen (`SignatureSourceKind::DirectCellScreen` with a quantified effect in the route's direction) counts as one supporting unit beside the supporting PubTator publications. It counts for every engine's candidate of that compound and target, because the majority rule weighs the evidence about the pair and not the engine that found it. The counter-evidence summary names each measurement. **One measurement weighs the same as one publication.** That is the plain reading of "counts as support", made in the build; changing the weight is a decision. Today the built-in screen library holds one such row, the Rarebase allopurinol → CDKL2 measurement, and `--no-curated` withholds it.

**The case-wide correction, as built.** `run_live_case` retrieves every target before choosing any tissue drug: Engine S is split into `gather_engine_s` (retrieval and one replication table per target tissue) and `finish_engine_s` (choosing and fetching the reported drugs), and `replication::correct_across` runs Benjamini–Hochberg once over every drug, in every target tissue, for every target the case tests (up to `--max-targets`). Each test reports the size of its family. A single-target command (`dr layer2 target`) still corrects over that target alone, which is the whole case it was asked about. A bigger family can only raise a q-value, so this can only remove Slot 3 fills.

**Measured** (controlled A/B, 2026-11-08: one cache date and the same flags, only the binary differing, `main` at 1c219fe against this change; both arms 16 of 16 entries, 7,605 of 7,615 requests replayed, the other 10 AlphaFold 404s that are never cached). **Nothing moves: the generated-set report is byte-identical and the anchor report identical.** Both effects are real and neither reaches a candidate here. No tissue drug replicated under the per-target correction (`D-062`), and a bigger family can only raise q, so there was nothing to remove. The one direct screen, allopurinol → CDKL2, has no opposing PubTator relation, so its support decides no contradiction. On the CDKL5 anchor the family is 5,202 tests (two targets × 2,601 neuron drugs) instead of 2,601.

**Reverses if:** the human sets a different weight for a screen measurement; or a case's targets turn out to share so many drugs that one family over-corrects relative to per-target families, which would argue for a hierarchical correction.

---

## D-064 — Free copies are read under `--free-copies`, and on eight pairs they added one sentence PubTator already indexes

**2026-11-08 · Status: active, off by default · Builds `D-058` step 3; leaves `OQ-24` a human task; opens `OQ-29`**

**Built.** Under the global `--free-copies` flag, a paper whose PubTator export has no body text is read from a legal free copy: Europe PMC's own open-access XML first, then PDFs that Unpaywall locates, published versions ahead of accepted manuscripts and preprints last. `crates/sources/` gains `europepmc`, `unpaywall`, `pdftotext` and `free_copy` (with a PDF section splitter and a JATS reader). The extracted text is cached under `(source, query, date)` with the URL it came from; the PDF is not. Engine L's `--extract` path and `dr extract probe` use it, and the funnel tallies a verdict per paper. Only `Read` and `NoOpenCopy` are claims about the paper (`D-023`); `OpenCopyNotReadable` (open only as a web page), `CopyUnreadable`, `CopyNotThePaper`, `UnpaywallNoRecord`, `NoDoi`, `UnpaywallNotConfigured` and `IndexUnavailable` are claims about access or about our indexes. A paper whose PubTator export failed is counted apart from one with no full text and is not sent to the free-copy route.

**The contact address** is read from `DR_UNPAYWALL_EMAIL` and sent to Unpaywall only: through its own client that follows no redirect and sends no `Referer` (a 3xx is `IndexUnavailable` and nothing is cached), kept out of cache keys, file names and error messages, and scrubbed from cached bodies in its plain, percent-encoded, entity-encoded, JSON-escaped and case-variant forms. Without it the Unpaywall route reports `UnpaywallNotConfigured` rather than an empty result.

**A downloaded file is untrusted.** A listed URL must be http(s) on a public host; a redirect must be https to a public host, five hops at most; the URL the bytes came from is recorded as the copy's provenance. `pdftotext` runs in a new directory with an unguessable name and mode 0700, with a cleared environment, after a `%PDF-` check, on at most 100 pages, writing to a pipe that is read up to a byte limit; past that limit or the time limit the process is killed and reaped. A copy must carry the paper's DOI or full title on its first pages, or it is `CopyNotThePaper`. An index answer must carry the fields that identify a real answer, and a body that fails that check is never cached.

**What keeps a free copy from passing for PubTator's text.** The document names its origin (listed URL, fetched URL, host, version, licence, format, retrieval date). Mentions found by name are `MentionSource::NameMatch` and ground as `Grounding::NameMatchOnly`, never a tagger tier; a gene symbol matches case-sensitively, so `REST` or `SET` does not match an ordinary word. Legends, including ones split across a blank line, dash-separated (`Figure 2 – …`, `Figure 2—figure supplement 1.`) or lower-case (`Fig. 2 nabumetone …`), and table bodies are `Section::FreeCopyLegend`, placed and never admitted as a measured result, because `D-058` makes figure-derived numbers their own tier, which needs a gold set first. **The splitter fails toward `Unknown`, and an unknown section cannot report a result:** a Discussion heading is recognised by its leading word (numbered, small caps, run into its first sentence, `Comment`, `Limitations`); an unrecognised heading inside Results that reads as a section closes it; a `Summary` is the abstract only before the body of a paper with no `Abstract` heading; an abstract ends after 350 words. In JATS, a nested section takes its own heading's section and tables and boxed text are not Results.

**Measured** (`dr extract probe --dry-run`, with and without `--free-copies`, 2026-11-08, one fresh cache, same binary, 8 pairs). Of 31 papers with no PubTator full text, 17 have no open copy listed in either index, 5 are open only as a web page, 6 are listed and could not be downloaded (5 distinct; Europe PMC's full-text service returned 500, and publisher and Europe PMC PDF renders returned 403), and 3 were read (2 Europe PMC XML, 1 PDF). None was refused as another paper. **Free copies added 1 sentence about a pair, across all 8:** dexamethasone → FKBP5 in PMID 41057957, and that sentence is PubTator's own search highlight for the paper, so PubTator indexes it; it returned no full text for that paper, which is why the probe's PubTator route did not reach it. Unpaywall reports both unsourced ADSS2 papers closed (PMID 36058289, DOI 10.1016/j.ejphar.2022.175234; PMID 40638403, DOI 10.2337/db24-1090), so `OQ-24` stays a human task. The control pair gives 4 sentences on 2026-11-08, from this binary and from the binary before this work (681662c), against the 6 this repository quoted from 2026-11-04 on an earlier binary; whether that drop is retrieval drift or an earlier code change is not established.

**What the measurement says.** On these pairs the bottleneck is access, not reading: most papers PubTator cannot read are not legally free anywhere, and the free ones that refuse automated download are publisher- or render-hosted. The route is worth keeping off by default and on when a case's key paper is known to be open.

**Open for review.** The PDF splitter recognises English headings only and was checked on three PDFs and on the cases above. A multi-word mixed-case heading inside Results is kept as a Results subsection, because that is how PLoS prints its subsections, so an unusual Discussion heading in that shape still reads as Results. Chemical names match whole words from the query name and PubTator's entity name, so salts, brand names and abbreviations (`valproate`, `VPA`) are missed. `pdftotext` drops glyphs (μ becomes `m`, ± becomes `6`), so a PDF reading can carry a wrong unit while its quote still verifies. A hostname that resolves to a private address is not caught, because the host check does not resolve names; Europe PMC's own full-text fetch follows redirects (it carries no secret, and its body must be JATS). The identity check refuses a copy whose DOI and title both sit beyond its first 20 KB, such as one behind a long cover sheet. A free-copy reading keeps `Provenance::Primary` with the copy and version in the locus, so a preprint has the published paper's tier (`OQ-29`). Not built: direct preprint-server lookup, HTML-only copies, figure readings.

**Reverses if:** a run with `--free-copies` on a real case finds a Slot 2 reading that changes an outcome, which would argue for turning it on by default; or the splitter is shown to admit an introduction's, discussion's or legend's number as a result.

---

## D-063 — Cancer-line evidence predicts the direction in neurons and muscle barely above chance

**2026-11-08 · Status: active · Answers `OQ-26`; sets the measured weight `D-058` requires; supports `D-062`'s replication rule and sets its chance rate**

`D-058` lets cancer-line L1000 evidence count toward a brain or muscle case only at a weight measured from data. `bench/calibration/l1000_tissue_transfer.py` (throwaway probe; writes nothing to `.dr-cache`) measured it over SigCom LINCS: every compound, dose and time profiled in a tumour line (GEO `sample_type == "tumor"`, 59 lines) and in NEU, NPC, SKB or SKL; one tissue and one tumour signature drawn per unit with a fixed seed; the 978 landmark genes. The question: when a tumour-line signature puts a gene in its top or bottom 5%, does the tissue signature move it the same way? `w = (agree − null)/(1 − null)`, against an empirical null that pairs each signature with a different compound's at the same dose and time. Intervals are bootstraps that resample compounds; per-gene Wilson intervals are too narrow because genes in one signature are correlated. The bootstrap keeps the null's pairing fixed and resamples only compounds present in both the real and the null sets, so the intervals leave out the null's own variance.

| Tissue | Compounds | Same side of median: rate, w [95%] | Same extreme 5%: w [95%] |
|---|---|---|---|
| NEU (neurons) | 2,264 | 0.512, **+0.020** [0.014, 0.026] | +0.008 [0.006, 0.009] |
| NPC (progenitors) | 3,236 | 0.519, **+0.035** [0.029, 0.040] | +0.015 [0.013, 0.017] |
| SKB (myoblasts) | 2,340 | 0.520, **+0.039** [0.032, 0.045] | +0.012 [0.009, 0.014] |
| SKL (muscle) | 168 | 0.518, **+0.035** [0.022, 0.046] | +0.010 [0.006, 0.013] |

Approved drugs only (exact name match to Every Cure's US-approved list, a lower bound): same-side w 0.027, 0.032, 0.027 and 0.035 for 166, 354, 309 and 25 compounds, every interval above zero.

**References on the same units** (same-side w): another tumour line for the same drug, dose and time 0.048–0.060; a repeat signature in the same tissue 0.082–0.130 — two signatures of one drug in one tissue agree on direction only 54–57% of the time. ("Repeat" means two signatures under the same compound name in the same cell line at the same dose and time; whether they come from different plates was not checked.) So neuron transfer is about a third of tumour-to-tumour agreement and a quarter of L1000's own reproducibility; muscle transfer is about three quarters of tumour-to-tumour.

**What it means.** The weight is above zero in every tissue, so `D-058`'s reversal condition (no better than chance) is not met, and it is small: a single cancer-line signature says little about a single gene in neurons. Part of that is L1000 itself, whose single-gene directions reproduce poorly even on a replicate plate. **One lever matters:** keeping a cancer-line hit only when a second tumour line agrees raises w two to three times in every tissue (NEU 0.053, NPC 0.075, SKB 0.089, SKL 0.102) and keeps about 12% of gene cases. Dose matters for SKL (w 0.066 at 10 µM, none at 0.12 µM) and not for NEU; direction and time do not.

**It supports `D-062`, and sets the chance rate `D-062` must use.** Repeat signatures of one drug in one tissue agree better than different drugs' signatures in the same cell line, dose and time, on both metrics and with every interval above zero: same side of the median w = 0.082–0.130, same extreme 5% w = 0.023–0.055 (NEU 0.034 [0.016, 0.055], NPC 0.054, SKB 0.055, SKL 0.023 [0.017, 0.030]). So replication measures the drug and not only plate structure, which was `D-062`'s reversal condition. **But the extreme-5% null is far from 5%.** Two different drugs in the same conditions land in the same extreme 5% 11.2–16.2% of the time, and a landmark gene sits in a given 5% tail of a tissue signature at 6.3–7.8%. A test that assumes a 5% chance rate overstates every replication; `D-062` therefore uses each gene's own tail and its actual rate, and names the shared-condition dependence that remains.

**What is not decided.** How the weight enters Slot 3 — the threshold that separates an emitted candidate from a `proposed_screens` entry — is `D-058` step 5 and is the team's to set. Not measured: inferred-tier genes, which include CDKL2, ADSS2 and AGT; why the SigCom-matched compound counts for NPC, SKB and SKL sit below `D-059`'s GEO-matched ones (compound names differ between the two; NEU's sits 4 above). One seed only for the final figures: the one alternative run also differed in input (32,614 against 32,659 signatures ranked), so it is not a seed sweep.

**Reverses if:** the same measurement on inferred-tier genes, or on the compounds Engine S actually selects (strong hits rather than all compounds), gives a materially different weight.

---

## D-062 — Opposing literature blocks only when it outnumbers the supporting literature, and a tissue signature counts only when the drug's effect replicates

**2026-11-08 · Status: active · Human decision on both questions; closes `OQ-27` and `OQ-28`; corrects `D-060`'s reading of its FDRs**

The human decided both open policy questions on 2026-11-07, choosing the recommended option each time:

| Question | Decision |
|---|---|
| When opposing literature counts as a contradiction (`OQ-28`) | **Majority rules.** Block only when opposing publications outnumber supporting ones. A mixed record is reported and does not block. The tally names contradictions |
| What a tissue-matched L1000 hit needs before it fills Slot 3 (`OQ-27`) | **The gene's rank within each signature**, rather than the enrichment statistic |

**Contradiction, as built.** Engine L fetches every chemical relation on the target's symbols and hands Layer 3 both lists, the relations in the route's direction and the opposing ones. `evaluate_counter_evidence` adds up PubTator's publication counts per compound on each side. More against than for is `ContradictsDirection`; any opposing count at or below the supporting count is `WeakensMechanisticClaim`, which is reported and does not block.

- **One relation counts once.** PubTator names the gene endpoint after the symbol queried, so the same relation comes back under `ADSS2` and under its former symbol `ADSS` (cached that way for hadacidin on 2026-11-06). The tally keys on the relation type per compound and takes the larger count.
- **It is not a count of distinct papers.** A paper indexed under two relation types counts twice, on whichever side it falls, and PubTator need not type papers equally often on both sides. The relations endpoint returns counts and no PMIDs, so distinct papers cannot be counted from it.
- **A contradiction is Slot 2's own failure,** `SlotFailure::ContradictedByLiterature`, whether or not an effect size is in hand: the literature has answered Slot 2's question with the opposite direction, which is a statement about the candidate (`FilledButFailed`) and not about our retrieval (`Unfilled`). The build error names it even when other slots are also unfilled, and lists those. The tally prints the contradicted count beside the Slot 2 failures, closing `D-061`'s reporting gap.
- **A report must have recorded both sides.** One serialized before supporting relations were kept does not deserialize, because reading the gap as "none supporting" would turn any opposing relation into a contradiction.

**Replication, as built.** Measuring before building changed what "the gene's rank" has to mean.

1. **`enrich/rank`'s single-gene z-score *is* the gene's rank in one signature**, rescaled to the standardised uniform: rank 12,326 of 12,327 gives z = 1.7316, against a bound of √3 = 1.732. So its p-value cannot fall below about 0.083, and its FDR, which is never below the p-value, cannot reach 0.05 whatever the data. **`D-060`'s FDR 0.48–0.89 did not show those 8 hits were noise; it showed FDR is the wrong statistic.**
2. **A cutoff on one signature's rank does nothing either.** Every hit retrieval returns is already at the extreme. What one rank cannot rule out is selection: thousands of signatures, hundreds of which put a given gene at an extreme by chance.
3. **So the rule asks whether the drug does it again.** SigCom's `fetch/rank` returns a gene's rank in any list of signatures (rank 0 = most decreased; verified against `enrich/rank` hits of known direction).
4. **And "an extreme" has to be the gene's own.** Genes are not equally variable. On the 2026-11-07 neuron data AGT sits in the top 5% of a signature's genes in 19.6% of all 4,452 signatures and SERPING1 in 18.7%, while CDKL2 and CDKL1 never do. Against a fixed 5% chance rate, seven drugs "replicated" on AGT; against AGT's own rate, none does. And no drug could ever replicate on CDKL2, the CDKL5 anchor's target, which would read as a finding about the drug when it is a property of the gene.

The rule: for each target tissue with L1000 cell lines, rank the gene in **every** chemical signature there. The tail is the gene's own most extreme `TAIL_FRACTION` = 5% of those ranks in the route's direction, and the chance rate is the share of signatures actually in it (5% up to ties). Per drug with `k` signatures, `m` of them in the tail, take the exact binomial tail `P(X ≥ m)`; Benjamini–Hochberg across every drug profiled in those cell lines; replicated when `q ≤ MAX_Q` = 0.05, compared against the constant and never against a threshold carried in the data. Each signature hit carries a three-state `TissueReplication` (`NotApplicable`, `NotTested`, `Tested`), and Layer 3 lets a tissue-matched L1000 hit fill Slot 3 only when it is `Tested` and passes; `NotTested` fails closed (`D-020`). The route reports every replicated drug plus the `--sigcom-limit` strongest that are not, so a near miss is visible with its numbers. It replaces `D-060`'s restricted `enrich/rank` call. A replicated fill's Slot 3 statement says the direction replicates in that cell type and that a rank is not a measured amount of target engagement, and names the dose and time as those of the drug's most extreme signature.

**The bar this sets is high.** In NEU, 1,810 of 2,601 drugs (70%) have exactly one signature, and one signature cannot survive a correction over thousands of drugs: its best p-value is the chance rate, about 0.05. So L1000 tissue lines can fill Slot 3 only for a drug profiled repeatedly there whose effect is consistent. The two numbers, 5% and q ≤ 0.05, are conventional choices and named constants in `crates/layer2/src/replication.rs`; they are policy, to be changed by decision and not tuned to the benchmark.

**Treating a drug's repeat signatures as independent is an approximation, and measured to be optimistic.** They share a drug and often a plate. `D-063` measured that two *different* drugs in the same cell line at the same dose and time land in the same extreme 5% 11–16% of the time, against 5% nominal. Some of that is each gene's own variability, which the gene-specific tail now absorbs; the rest is shared conditions, which makes `m` more likely to be large under the null than the binomial says. Every test reports the assumption next to its numbers.

**Two instrument defects found on the way.** `fetch/rank` returns at most 4,000 signatures with a `200`: asked for NEU's 4,452 it returned 4,000. The client asks in batches of 2,000, and `parse_fetch_rank` refuses a short reply (`LincsError::FetchRankShort`) and a reply whose rows are not exactly one rank for each signature asked for (`FetchRankMismatch`), because a truncated or thinned screen understates the correction and looks like a smaller dataset (`D-023`'s rule, for a fourth API). Each batch is cached under a digest of its signature ids, so a reply is only ever served for the list it answered.

**Measured** (controlled A/B, 2026-11-08: one cache date and the same flags, only the binary differing; all three arms ran 16 of 16 entries). Arm B is the contradiction rule before review (254718d), E adds its review fixes, F adds replication with its review fixes. B replayed the date's cache and fetched live only the two entries Ensembl had refused on the cold pass; E replayed all but 10 AlphaFold 404s, which are never cached; F's 198 live fetches are requests no earlier arm made (`fetch/rank` batches under their new keys, and labels for compounds it newly nominates). **Every METRICS line on the generated set and the anchor report are identical across the three arms**: abstention 16 of 16, recall 0%, 19 negatives rejected, 0 false positives; anchors recall @1 50.0% on the default (curated) arm.

- **Contradiction.** 143 of 479 eligible candidates are Slot 2 failures contradicted by the literature (454 of 1,989 considered), the same in B and E: counting a relation once across a gene's symbols changes no candidate in this set. Under replication (F), 142 of 479. The figure is not comparable with the 253 that `D-061` measured under the any-opposing rule, which was a different date.
- **Replication.** Slot 3 fills fall from 8 to **0** over eligible candidates and from 55 to 0 over everything considered. No drug replicates on any target in this set against its gene's own rate. On 2026-11-07 the rule as first built, with a fixed 5% chance rate, left 2 eligible fills (pazopanib and tetrabenazine on AGT), and point 4 above is why those were artifacts. So L1000 tissue lines fill Slot 3 for nothing in the generated set today, and Slot 3 is again unfilled on every eligible candidate.

**Open for review.**
- **A replication test that ran and failed is tallied as Slot 3 unfilled.** Slot 3 has no `FilledButFailed` state, so an untested hit, a tested hit that failed and a hit outside the target tissue look the same in the per-slot tally; only the rationale tells them apart (`D-035`'s pattern). **Decided 2026-11-08: it stays unfilled (`D-065`).**
- **Engine S evidence never counts as support.** The majority rule weighs PubTator relations only, so a direct-screen Engine S hit with no PubTator relation in its direction is still contradicted by a single opposing record. That matches the decision's wording ("publications") and is the case the decision set out to avoid. **Decided 2026-11-08: a direct-screen measurement counts as one supporting unit (`D-065`).**
- **The correction is per target and per tissue,** not across a case's up to three targets. **Decided 2026-11-08: one family across the case (`D-065`).**
- **A contradiction outranks Slot 2's other failures** in the tally, so a contradicted candidate whose number also measures the wrong thing is counted only as contradicted; and on the Engine L path a failed Slot 4 check replaces the contradiction in the one-line reason while the build error keeps it.

**Also found: a compiled-in audit cites a figure for an unsourced number.** The metformin → ADSS2 informational audit in `crates/layer3/src/counter_evidence.rs` reads "1.80-fold mRNA/protein ... in healthy rat gastrocnemius" with provenance "Cheng et al. 2022 Fig 3". `D-057` found that number in no document this repository holds, so the figure attribution is equally unsourced. Added to `OQ-24`'s list for the human pass rather than changed here, because the human chose to confirm before anything changes.

**Reverses if:** the contradiction half, when a count of distinct papers per side becomes available and disagrees with the relation counts on a material number of candidates. The replication half, if repeat signatures of one drug in a tissue stop agreeing better than different drugs' signatures in the same conditions (`D-063` measures that they do, on both metrics), in which case replication would be measuring plate structure rather than the drug.

---

## D-061 — Counter-evidence never read the literature, and reading it contradicts half the eligible candidates

**2026-11-06 · Status: active · Human go-ahead; the thirteenth instance of a check whose input was discarded before it ran; opens `OQ-28`**

`evaluate_counter_evidence` is documented to check "PubTator 3 relations on the target gene plus curated primary-literature audits". All three production call sites (`crates/layer3/src/lib.rs`, the Engine S, Engine L and pathway loops) passed an **empty** relation list. The relations existed. Engine L fetches every relation on the target's symbols, and its direction filter discarded the opposing ones — exactly the ones counter-evidence looks for. So only the four hand-written audits ever ran, and every report read as a literature search that found nothing. Found by the subagent that drew the architecture diagram, because the diagram had no honest way to label the node.

**Fixed.** Engine L keeps the opposing chemical relations, each with the provenance of the response it came from. `TargetCompoundReport` carries them as `CounterLiterature::Searched { opposing }` or `NotSearched` — a state, not an `Option`, for `D-023`'s reason. `evaluate_counter_evidence` takes that state as a required argument and records it as `LiteratureSearch` in its report. The pathway-node call site passes `NotSearched`, since Engine L never queries a pathway node's relations, and its report now says so instead of reading as clean (`D-020`). A finding's provenance is now the response's own, carrying its query date; it was `Utc::now()`, which dated the claim to the print run and made two runs of one cache differ.

**Measured by controlled A/B** on top of `D-060`, same UTC cache date, only the binary differing, 100% cache replay: **both labeled sets' reports are byte-identical.** That is expected. A contradiction keeps a measured effect out of Slot 2, and Slot 2 is already unfilled on all 479 eligible candidates. What the fix changes is underneath, read from per-case `layer3 run --format json`:

| generated set, 16 entries | |
|---|---|
| candidates whose target's relations were searched | 1,989 |
| contradicted by at least one opposing relation | **909 (45.7%)** |
| eligible approved drugs searched | 479 |
| eligible contradicted | **253 (52.8%)** |
| opposing publications per contradicted candidate | 1: 290 · 2–4: 313 · 5+: 306 |
| by engine | Engine L 908, Engine S 1 |

Anchors: allopurinol on CDKL2 and metformin on ADSS2 were both searched (15 and 11 opposing relations on their targets, all for other compounds) and **neither is contradicted**. Both still emit.

**What the numbers say about the rule, not the fix.** 908 of the 909 are Engine L candidates. They reached the list *because* PubTator indexes a relation in the desired direction, and PubTator also indexes the same pair in the opposite direction. The rule the code has always had treats **any** opposing relation as `ContradictsDirection`, so one opposing paper outweighs any number of supporting ones. 290 contradictions rest on a single publication. That rule was never exercised until now. It costs nothing today and would block about half of all eligible candidates the day Slot 2 fills. Whether it is the right rule is `OQ-28`, not decided here. This is `D-038`'s shape: fixing the input made a gate fail far more, and the gate had only ever looked correct because it never ran.

**Also left open: the tally cannot see a contradiction.** A contradicted candidate is withheld as "Slot 2 unfilled", with the contradiction on its record but not in the per-slot counts. That is `D-035`'s reporting gap for a non-slot rejection. Moot on today's numbers, since Slot 2 is unfilled everywhere, and listed in `OQ-28`.

**Reverses if:** nothing about the plumbing. The rule it now enforces is what `OQ-28` may change.

---

## D-060 — Engine S asks for neuron and muscle signatures, and the first eligible Slot 3 fills rest on hits no better than noise

**2026-11-06 · Status: active · Human go-ahead; acts on `D-059`; partly decides `OQ-14`'s retrieval half; opens `OQ-27`**

Engine S posted `/enrich/rank` for one gene over every cell type and read the top `--sigcom-limit`, which are nearly always cancer lines. Measured on CDKL2: its best neuron signature ranks **212th** over all cell types. `D-059` showed L1000 profiles iPSC neurons and primary skeletal muscle for hundreds of approved drugs, and the pipeline had never asked for them.

**Built.** For each tissue a case targets that has L1000 cell lines — brain: `NEU`; skeletal muscle: `SKB`, `SKL` — Engine S also ranks within that tissue's chemical signatures. It uses the same endpoint with a `signatures` list, verified live before building: the restricted call returns NEU signatures first, while the unrestricted call never reaches them. **Retrieval only.** Slot 3 is still decided by `match_evidence` on each returned signature's own tissue label, so the table `tissue_matched_cell_lines` widens where Engine S looks and decides nothing (invariant 6). Neural progenitors are left out until `OQ-26`'s calibration can say whether a progenitor counts. Myoblasts are in, because they are nearly all of L1000's muscle data (2,450 compounds against 169 for `SKL`) and carry the same question; every hit names its cell line.

**A vocabulary gap the change would otherwise have hit.** SigCom labels SKB and SKL `skeletal muscle organ`, which `classify` did not know. Without it every muscle signature would have been `UnknownEvidence` and failed Slot 3 on our vocabulary rather than on biology, and the A/B would have reported "muscle signatures retrieved, none matched" as a finding about muscle. Added from a live response, which is the vocabulary's rule for adding a term.

**Measured by controlled A/B** (`D-032`). Same UTC cache date, same flags (`--structures`, `--redundancy`, `--ema`), only the binary differing. Arm A was a 100% cache replay whose metrics match the earlier `D-056` run exactly. Arm B made 159 live requests, all for the new queries.

| generated set, 16 entries | before | after |
|---|---|---|
| compounds considered | 1,937 | 1,989 (+52, every one of the 11 entries) |
| eligible approved drugs | 471 | **479** (+8) |
| eligible with Slot 3 filled | **0** | **8** |
| eligible with Slot 2 unfilled | 471 | 479 |
| eligible failing Slot 4 | 192 | 193 |
| METRICS (abstention, recall, negatives, emissions) | — | **identical** |

Anchors: identical metrics. The 8 are olaparib on UTRN (SKL), beclomethasone dipropionate on RYR3 (SKB), and on neuron signatures dinoprostone (CYP27B1), regorafenib (MANBA, fails Slot 4), givinostat (MBD4, in two entries), tetrabenazine and celecoxib (FDXR). **These are the first eligible candidates ever to satisfy Slot 3 on the generated set.** Emissions stay at 0 because Slot 2 is unfilled on all 479. So `D-037`'s statement that closing Slot 3 alone moves emissions from 0 to 0 still holds, now measured rather than predicted.

**The finding that matters more than the count: every one of those 8 hits has FDR 0.48 to 0.89.** Engine S applies no significance threshold. A signature fills Slot 3 if it moves in the right direction in the right tissue, however weak the call. Their z-scores sit at 1.67 to 1.73, the saturation band `D-033` measured for single-gene rank enrichment. This was always true of the cancer-line hits; it was invisible because none of them was ever tissue-matched. It is harmless today, because nothing reaches emission without Slot 2. It would stop being harmless the day Slot 2 fills: a candidate could then emit on a Slot 3 that is noise. **Not fixed here**, because a threshold is a policy choice (`OQ-27`).

**Reverses if:** the calibration (`OQ-26`) shows that neuron signatures from L1000 do not agree with brain biology better than cancer-line ones. Retrieval would then buy nothing a weighted cancer-line hit does not.

---

## D-059 — L1000 profiles neurons and skeletal muscle for hundreds of approved drugs, and the pipeline has never asked for them

**2026-11-06 · Status: active · Withdraws `OQ-14`'s premise and three `CLAUDE.md` statements of it; answers `OQ-26`'s feasibility question; narrows `OQ-16`; reorders `D-058`**

`OQ-14` has said since `D-031` that "L1000's panel has no brain or skeletal-muscle line, so Engine S can never satisfy Slot 3 for a neurological or muscular disease", and `CLAUDE.md` gave the evidence: **0** skeletal-muscle and **19** brain/CNS signature records in the cache. **Those were counts of what we had asked for, not of L1000.** Measured from the public metadata — `GSE92742` and `GSE70138` `cell_info` and `sig_info` from GEO, fetched 2026-11-06, 312,438 compound signatures over 21,299 compounds, with cell groups as explicit `cell_id` lists:

| non-cancer cell type | cell_ids | compounds profiled | also in a tumour line at the same dose and time | on Every Cure's US-approved list (name match, lower bound) | approved and calibratable |
|---|---|---|---|---|---|
| iPSC-derived neurons | NEU, MNEU.E | **2,659** | 2,260 | **200** | 179 |
| iPSC-derived neural progenitors | NPC, NPC.CAS9, NPC.TAK | 3,651 | 3,265 | 424 | 404 |
| primary skeletal muscle, myoblasts | SKB, SKL, SKL.C | **2,570** | 2,569 | **386** | 386 |

Reproduce with `bench/calibration/l1000_tissue_overlap.py` (command in its docstring). The one neural-origin tumour line, SH-SY5Y, carries 0 compound signatures.

**Two things kept this out of sight.** L1000's own metadata gives the neuron lines no `primary_site` (`-666`), so a search of the GEO files by tissue label misses them; SigCom LINCS does label them `central nervous system` (`UBERON:0001017`), and the 14 NEU signatures already in our cache match the tissue check. And Engine S retrieves the top `--sigcom-limit` signatures per target, ranked over every cell type, and that ranking is dominated by cancer lines. The neuron signatures it did retrieve named screening-library compounds: `BRD-A32241587`, one of `D-032`'s three spurious emissions, emitted on an NEU signature. **So Slot 3 being empty on the generated set is at least partly a retrieval choice and not an absence of data.** How much of it is unmeasured until Engine S asks for these cell lines. This is `D-041`'s `text_hl` lesson a second time: a zero from a retrieval that never asked.

**Per-gene values are reachable per query, and they are directions, not amounts.** The cached record's `persistent_id` resolves to a per-signature level-5 file (checked: `L1000_LINCS_DCIC_CPC013_NEU_24H_C08_BRD-A32241587_10uM.tsv`, HTTP 200, 217,071 bytes, 12,327 genes). Its value column is a **characteristic-direction coefficient**, −0.058 to +0.045 in that file: one component of a unit-normalised direction over all genes. That says which way a gene moved and how much it contributes to the overall shift, not by how much it changed — the class "an enrichment statistic is not an effect size" names — so it **cannot fill Slot 2** and must arrive as `EffectEvidence::DirectionOnly`. GEO's level-5 MODZ matrices are 20 GB and 5 GB compressed and hold robust z-scores, which are not fold changes either.

**Consequences.**

1. **`OQ-26` is answerable from L1000 alone.** 179, 404 and 386 approved drugs, and 2,260, 3,265 and 2,569 compounds overall, have a non-cancer neural or muscle profile paired with a tumour-line profile at the same dose and time. Direction agreement is what characteristic-direction coefficients measure, so the calibration needs no new data source. The Rarebase screen becomes a bonus, not a dependency. Calibrate on the 978 landmark genes: CDKL2 and ADSS2 are inferred tier and CDKL5 is not measured.
2. **`D-058`'s order changes.** Take tissue-matched evidence at full weight where it exists before transferring evidence across tissues at a discount. Engine S should ask for NEU, NPC, SKB and SKL signatures directly on brain and muscle cases. Whether neural *progenitors* count as a brain match or as a nearby tissue is a question the calibration can inform; it is not decided here.
3. **None of this fills Slot 2.** A tissue-matched direction fills Slot 3. "By how much" still needs a magnitude from the literature (`OQ-13`, `D-058`'s free-copy reading) or a fold change computed from lower-level L1000 data (`OQ-16`).
4. **For the anchors:** allopurinol was profiled in 7 lines, none neural or muscle. Metformin was profiled in 14, including NEU and NPC at 10 µM for 6 h and 24 h. Imeglimin was not profiled.

**Reverses if:** SigCom's served signatures turn out not to include what GEO lists. Checked for NEU and NPC, both present in our cache; **not checked for SKB or SKL**, which have no record in our cache.

---

## D-058 — Evidence from a nearby tissue counts at a measured weight, and papers are read from free copies, figures included

**2026-11-06 · Status: decided, not built · Human decision on four questions; changes how Slot 3 is satisfied; puts `OQ-16` on the critical path; opens `OQ-26`; partly decides `OQ-14`**

Slot 2 and Slot 3 are each unfilled on all 471 eligible candidates on the generated set, so no candidate can be emitted however the other checks fare. The human proposed two responses — read papers better, and let evidence from a less relevant tissue count at a lower weight instead of not at all — and decided four questions on 2026-11-06:

| Question | Decision |
|---|---|
| Where papers the pipeline cannot read today come from | **Other free copies**: open-access versions outside PubMed Central — Europe PMC, preprint servers, author manuscripts via Unpaywall. Not team-supplied PDFs, not subscription access |
| Numbers that appear only in figures | **Counted automatically, at a lower trust tier** |
| What evidence from a less relevant tissue may do | **Both, by threshold**: above a confidence threshold, an emitted candidate labelled with the tissue its evidence came from; below it, a `proposed_screens` entry |
| Where the tissue weights come from | **Measured from data**: compounds measured in both tissues, by how often the effect agrees |

**What changes in the evidence contract, and what does not.** Invariant 1 keeps its core: an *absent* slot still blocks emission. What changes is that Slot 3 becomes graded rather than binary. `TissueMatch::Match` fills it at full weight, evidence from another tissue fills it at a **measured** transfer weight, and no evidence at all still blocks. This is the tiered admission `D-017` made conditional on calibration and `D-024` did not supply — **the condition is kept, not waived.** `ContextMatch::Transferred` (`D-044`) is the precedent: a transfer between biological systems stated next to the number rather than assumed by the reader. Nor is this `OQ-14`'s forbidden move of relaxing Slot 3 to make the benchmark emit: if the measured weight comes back at chance agreement, cancer-line evidence contributes nothing, and that is an acceptable outcome of the measurement.

**The order of work follows from the decisions.**

1. **Calibrate first.** "Measured" rules out a placeholder weight, so nothing from another tissue may count until its weight exists. That needs a dataset with the same compounds and genes measured in a cancer line and in neurons or muscle (`OQ-26`).
2. **Real per-gene numbers from cancer-line signatures** (`OQ-16`). A weighted Slot 3 alone moves emissions from 0 to 0, because Slot 2 is also unfilled on all 471 (`D-037`). With real numbers, one signature can fill Slot 2 and supply a weighted Slot 3 together, so `OQ-16` is now on the critical path rather than a sibling of `OQ-14`.
3. **Free-copy retrieval.** Europe PMC, preprint servers, Unpaywall. Every fetched document is cached under `(source, query, date)` (invariant 4). PDF to text by shelling out to `pdftotext`, as BLASTP and Foldseek are shelled out to.
4. **Figure readings as their own tier.** A number read off a chart has no quote to match, so `verify` cannot check it against the article. It gets a provenance tier below a text-verified reading, is never promoted (invariant 2), and its tier travels into the score. **Its trust level is measured too**, by the decision in the table's last row: a small hand-read figure gold set before figure readings count.
5. **The threshold.** Once calibrated numbers exist, someone has to choose the confidence that separates an emitted candidate from a lab-test entry. That is a policy choice about acceptable risk, not a measurement, so the team sets it.

**Checked before recording: the free-copy route does not reach the two unsourced ADSS2 papers.** Europe PMC, queried 2026-11-06: PMID 36058289 and PMID 40638403 are both `isOpenAccess=N`, `inPMC=N` and `hasPDF=N`, with "Subscription required" as the only full-text link. Unpaywall was not queried because it requires a contact email on every request. So `OQ-24` stays a human task under this decision.

**Reverses if:** calibration finds that direction agreement between cancer lines and neurons is no better than chance across the compounds available. Then the weight is zero by measurement and cancer-line evidence stays out of Slot 3, where `D-017` left it.

---

## D-057 — Two of the three built-in anchor measurements have no source in this repository, and the antibody detail never established one

**2026-11-06 · Status: active · Withdraws a claim in `D-055`, `D-048`, `CLAUDE.md`, `docs/worklog.md` and five doc comments; widens `OQ-24`**

`D-055` found that neither curated ADSS2 number is reachable from inside the system and called it "an auditability finding and not an accusation", on this reasoning: the curated comment names `ABclonal A6516`, immunogen residues 1–280, which is methods-section detail, "so a human plainly did read the full paper". **That inference does not hold.** The antibody and its residue range are in `data/ADSS1 Myopathy Paralog Compensation Summary.docx`, which records looking the catalogue number up "per the paper's Methods sections 2.10 and 2.11" against the manufacturer's product data. The detail travels with our own document, not with the figure, so citing it says nothing about whether anyone read the magnitude.

**Traced by hand through every file in `data/`** — six Office documents and two PDFs, searched for each magnitude, each PMID, each statistic, the dose, the timepoint and the cell model:

| Measurement | Where it lives | Source in this repository |
|---|---|---|
| Allopurinol → CDKL2, 2.53x, q 0.059 | `ScreenLibrary::builtin()` | **Found.** `data/Edited Potential N=1 Drug Repurposing Study of Allopurinol in CDKL5 Deficiency Disorder.pdf`, Figure 1 caption: *"Allopurinol upregulates the expression of CDKL5 paralog by 2.53 fold, without negatively affecting cell viability."* The same PDF gives the glutamatergic-neuron model, `10 uM`, `24 h`, and attributes the screen to Rarebase PBC |
| Metformin → ADSS2, 1.80x, padj 0.03 | `CURATED_LITERATURE_MEASUREMENTS[0]` | **None.** The ADSS1 summary names Cheng et al. 2022 (PMID 36058289) and states the direction with mRNA/protein concordance. It states no magnitude, no p-value and no figure number |
| Imeglimin → ADSS2, 1.68x, padj 0.04 | `CURATED_LITERATURE_MEASUREMENTS[1]` | **None.** Neither `imeglimin` nor PMID 40638403 appears in any file in `data/` |

Two details of the screen row are also absent from that PDF's *text*: `q 0.059`, which is plausibly inside the Figure 1 image, and the paralog's identity as **CDKL2** — the PDF says "a CDKL5 paralog that is known to phosphorylate the important CDKL5 substrate EB2", and CDKL2 is named in the decks and the email thread. All three rows entered in `6ceedb5` (2026-10-22, the first Phase 1 commit).

**So the two ADSS2 numbers are unsourced, not merely unauditable.** They are absent from the documents this repository holds *and* from every text the pipeline can retrieve, and the papers they cite are real but state them nowhere reachable. They may well be correct and read off the PDFs by a person; nothing in the project records that, which is the state the "never fabricate a citation" rule exists to prevent. The resolutions are to confirm each number against its figure or to delete it. `OQ-24` now says that instead of asking for a provenance note on a number assumed good.

**The screen row is a different problem, not a smaller one.** It is internally sourced and **externally unverifiable**: the Rarebase screen is unpublished and its data unreleased, so no reviewer outside that collaboration can check the one measurement the CDKL5 anchor's entire result rests on. That wants the collaborator to publish or release, not a human pass.

**And "both anchor emissions rest on those two numbers" was wrong in seven places.** The CDKL5 emission rests on the screen row; the ADSS1 metformin emission rests on the metformin row; **the imeglimin row carries nothing**, because invariant 7 rejects the compound (`OQ-25`). One consequence is load-bearing: `D-048` justified `ExperimentalCondition::Unstated` being reported rather than gated by saying gating "would withdraw two emissions", but `ScreenEntry` has always carried `dose` and `timepoint`, so gating would withdraw **one** — the ADSS1 metformin emission. The decision is unchanged and its stated cost was doubled.

**What does not change.** `--no-curated`'s `recall @1 0.0%` is still what the system can establish on its own, and withholding all three still gives 100% abstention on both anchors. `Unstated` stays reported and not gated, for a reason this record strengthens: a dose written into that table today would be invented, and so, it now turns out, would any claim about where its magnitude came from.

**Reverses if:** someone produces the source — a figure panel, a supplementary table, a correspondence thread — for either ADSS2 number, in which case this becomes `D-055`'s auditability finding again and `OQ-24` narrows back to recording the condition.

---

## D-056 — A drug approved abroad is a drug: non-US approvals resolve and may be emitted
**2026-11-06 · Status: active · Closes `OQ-18`; opens `OQ-25`. Human decision on both halves**

The approval gate resolved only against OpenFDA SPL labels, so a medicine approved outside the US became `RegulatoryStatus::Unresolved` — a state whose own rejection reason says the compound "may not be a drug at all". For **imeglimin**, approved in Japan and already present in Engine L's ADSS1 literature hits with a curated Slot 2 effect, that was false. `D-048` had fixed the *reason string* to name the jurisdiction; the state was still wrong.

Both halves of `OQ-18` were put to the human on 2026-11-06 and decided:

- **Non-US approvals resolve and are emittable.** A new `ApprovedOutsideUs` state, emission admitted, jurisdiction carried.
- **OTC monograph products stay non-emittable.** `OQ-15` unchanged: lawfully marketed is not approved.

### Why `is_approved()` did not change

`is_emittable()` is a separate predicate. Widening `is_approved()` would have silently moved three other callers that ask different questions — Engine P's confidence weighting, the benchmark's eligible population, and the direction check's own assertion — and `D-034` is the record of what conflating two of them cost. The emission gate reads `rejection_reason()`, so admitting the new state was one arm; the eligible population in `dr_bench` was changed deliberately to `is_emittable()`, because counting an emittable candidate as never-eligible understates what evidence is missing.

### What EMA is, and what it is not

**EMA publishes no per-query API.** It publishes one spreadsheet, regenerated daily. A bulk file fits invariant 4's `(source, query, date)` key poorly for the reason `OQ-16` already records about GCTx matrices — there is no query to key on — so it loads from a path like the AbbVie paralog screen, and the file's own generation timestamp dates the claim. `EmaLookup` is a **state, not an `Option`**, and a required argument threaded to the single resolution site, because `D-028` is what happens when an inner layer can default a global input away.

**The centralised procedure is not "approved in the EU"**, and measuring that before building was the point:

| query | centralised register |
|---|---|
| **ganaxolone** | **authorised** — Ztalmy, `EMEA/H/C/005825` |
| metformin | 24 rows, every one a fixed-dose **combination** |
| allopurinol | 1 row, a **withdrawn** combination |
| nabumetone | absent |
| **imeglimin** | **absent** |

2,310 human products, **1,564 authorised**. Old generics are authorised nationally by member states and are not here. **So EMA did not fix the case that motivated it** — imeglimin was never filed centrally and is still `Unresolved`. That is `OQ-25`, and it wants PMDA. EMA is *complementary* to OpenFDA, and well matched to a rare-disease project for exactly the reason it is poor for generics: it is where new actives, biologics, orphan and advanced-therapy products are.

A combination authorisation never yields an identity, which is `D-036`'s call with an EMA number in place of a UNII: a five-substance approval does not establish that one ingredient is approved alone. `EmaMiss` has three states because absence from the register, a combination-only match and a withdrawn authorisation are three different claims, and only the last two are about the compound at all.

### Measured

Controlled A/B on the generated set, same cache date, **only `--ema` differing**:

- **Eligible population 453 → 471**, +18 across 8 of 11 entries. Eighteen compounds the tally called "not approved drugs and never eligible" are drugs the EU authorised.
- **Every METRICS line identical.** Abstention 100%, emissions 0, recall `@1 0.0%`, negatives 19/19/0. Slots 2 and 3 still block every newly eligible candidate, exactly as `D-037` predicts, so this corrects what the per-slot tally *claims* rather than what is emitted.
- **Anchors unchanged**: 2 of 2 ran, recall `@1 50.0%`, MRR 0.500, 1 emission. Allopurinol resolves from its US label and the EMA path is not load-bearing for it — asserted in `direction.rs` with `EmaLookup::NotConfigured`.
- `ApprovedOutsideUs`'s `summary()` leads with the jurisdiction and contains **`NOT FDA-approved`**, because the decision to emit these means a clinician will read one.

### What this costs

**An emitted candidate may now be a drug no US clinician can prescribe.** That is the decision, taken deliberately, and the mitigation is that the status string says so in those words and `NonUsJurisdiction::is_prescribable_in_the_us()` is a method rather than a comment. `NonUsJurisdiction` has **no US variant**, so `ApprovedOutsideUs` cannot be constructed claiming a US approval — invariant 7's self-consistency argument one level down. `CompoundAccession::ema_product` accepts `EMEA/H/C/` only, because 400 of the 2,759 product numbers are veterinary and a veterinary authorisation must not become a candidate's identity.

**On testing against a file the repo does not carry.** `data/` is gitignored, so the matcher is tested against a committed fixture in EMA's real layout (banner rows above the header, `Category` first, `;`-separated INN lists) and the assertions about the real register are `#[ignore]`d **with their reason printed**. A test that returns early when its input is absent reports `ok`, which is `D-020`'s rule — an unevaluated check must never report a pass — inside the test harness.

**Reverses if:** an emitted non-US candidate reaches a clinician who reads it as prescribable, which would mean the status string is not doing its job and the jurisdiction needs to be a louder field on the candidate rather than inside the status. Or if `--ema` starts being passed inconsistently between runs, which would make the eligible tally incomparable across them in exactly the way `D-028` describes — the provenance line on stderr exists to make that visible.

---

## D-055 — Neither curated anchor measurement is auditable from inside the system, and the one retrievable number in their papers is a metabolite
**2026-11-06 · Status: active · Sharpens `D-044`(c) and `D-046`; opens `OQ-24`**

`CURATED_LITERATURE_MEASUREMENTS` compiles two hand-read Slot 2 fills into the binary — metformin → ADSS2 at **1.80x** (PMID 36058289) and imeglimin → ADSS2 at **1.68x** (PMID 40638403). `D-044`(c) recorded that `recall @1 50.0%` has always measured a pipeline holding one of its own answers, and `CLAUDE.md` said the two numbers were "worth closing by re-reading the papers". Measured today, by running `--extract` on the ADSS1 case and then fetching both papers:

| | metformin (36058289) | imeglimin (40638403) |
|---|---|---|
| PMC full text | **none** (`pmcid -`, `body_text false`) | **none** |
| magnitudes in all retrievable text | **0** | 1: `2.98-fold` |
| what that magnitude measures | — | **adenylosuccinate (S-AMP), the metabolite** |
| what the abstract claims | "up-regulated the expression of adenylosuccinate synthetase (ADSS)" | ADSS mRNA and protein "elevated" |

**Neither 1.80x nor 1.68x appears anywhere the pipeline can reach.** Both abstracts state a direction and no magnitude, and there is no full text for either paper. So the metformin number, which carries the ADSS1 anchor's emission, and the imeglimin number, which carries nothing because invariant 7 rejects the compound, are both unauditable from inside this system.

**~~This is an auditability finding and not an accusation.~~ Withdrawn by `D-057` (2026-11-06).** This paragraph argued from the antibody catalogue number in the curated comment — `ABclonal A6516`, immunogen residues 1–280 — that "a human plainly did read the full paper". That detail is in `data/ADSS1 Myopathy Paralog Compensation Summary.docx`, which cites the paper's Methods sections for it, so it travels with our own document and evidences nothing about the magnitude. Tracing all of `data/` by hand found **no source for either number**: they are unsourced, not merely unauditable. The numbers may still be right; the repository records nothing either way.

**The extraction route refused the trap, which is the good news.** The one magnitude in the imeglimin paper is the metabolite's 2.98-fold, and PubTator tags `Adenylosuccinate` as a chemical, so the funnel offered it both as the measured entity (agent imeglimin) and as a candidate *agent*. The model refused both: Rule 4, "the only magnitude belongs to the metabolite adenylosuccinate (S-AMP), not to ADSS transcript, protein or activity", and Rule 1, "adenylosuccinate is not the agent here". **That is `D-043`'s measurand requirement and the "an enrichment statistic is not an effect size" class working on live anchor data, in the one paper where getting it wrong would have manufactured an anchor's Slot 2 out of a metabolite pool.** The funnel reported `2 statement(s) about a pair | 2 read by the model | 0 verified`, and `why_no_reading()` correctly says every sentence was refused rather than that the literature is empty.

### How this changes what the anchor figures mean

`D-046` established that neither anchor's Slot 2 is *in the retrievable literature*. This adds that the substitute is not checkable either. Three consequences:

- **`--no-curated`'s `recall @1 0.0%` is the figure that reflects what this system can establish.** The 50.0% arm is a pipeline plus two unverifiable constants, and that is now measured rather than argued.
- **Re-reading the two papers is no longer a tidiness task.** There is no retrievable text to fall back on, so the PDFs are the sole record of both numbers *and* of the conditions `D-048` left as `Unstated`. One human pass closes `OQ-24` and the condition gap together.
- **`OQ-13` cannot rescue these two pairs even when it is solved.** Extraction reads retrieved text, and for these two PMIDs there is none. That is `D-046`'s conclusion arriving by a second route.

**Reverses if:** the papers turn out to be retrievable another way — a publisher API, or PMC embargo lifting on either — in which case the numbers become checkable without a human and `OQ-24` becomes a fetch. Nothing here reverses on re-reading the PDFs: that would *close* it, by recording the figure panel and condition next to each number.

---

## D-054 — A 404 is an answer, and the instrument that was built to stop discarding outcomes discarded two of its own
**2026-11-06 · Status: active · Closes `OQ-22`; closes `OQ-21`'s framework half with "no framework"**

`D-052`'s counter reported `7379 request(s): 7369 cached, 10 live, 10 failed` on the generated set, and **nothing could say which source or which query**. Measured today: **all ten are 404s, and zero requests failed.**

They are AlphaFold prediction lookups, confined to BM-M001 (DMD) and BM-M007 (RYR1), five each. Verified directly: `P21817` (RYR1, 5,038 aa) returns **404**, while `P11532` (DMD) and `P46939` (UTRN) return 200. AlphaFold DB excludes very long sequences and the RYR family is ~5,000 aa throughout, so the model does not exist and no retry will produce one.

`D-029` decided in terms that **a 404 is an answer** — `openfda` depends on it, mapping one to `RegulatoryStatus::Unresolved`, which is a result about the compound. `get()`'s `inspect_err` bumped `failures` for every `Err`, so a successful "there is no such record" was reported as a failure. That is `D-037`'s defect in a counter instead of a tally: **the name asked a different question from the code.** It is the more dangerous direction, because `10 failed` invites either dismissal as noise or a hunt for a bug that was never there — and it got the second from me before it got the first.

### What this cost, and it is not nothing

Dimension 2 (domain-restricted structural similarity, `D-027`) **cannot be computed for the RYR paralogs at all**. Its weight is 0.10, so by `D-047` those candidates carry a composite interval 0.10 wider than a fully measured one, and **that width is permanent** — it is not missing data waiting on a fetch, it is a structure that does not exist. An unscorable dimension and an unscored one are different claims and the interval cannot tell them apart. Worth knowing before anyone reads a contested RYR1 ranking and goes looking for the measurement that would settle it.

### What was built

- **`FailureKind`, four states, split by who owns the fix** — which is `D-029`'s own reasoning made into a type. `NoSuchRecord` is an answer; `HostRefused` costs coverage and never correctness; `RequestRejected { status }` and `BodyUnusable` are ours, and `is_probably_ours()` is what earns a line in the output.
- **`TrafficCounts::absent`, counted apart from `failures`.** A 404 is still one live request, so `total()` and `cache_hit_rate()` are unchanged.
- **`FailedRequest` keeps the source, URL, kind and attempts**, so a run that is short of data can say what it is short of without a second run to find out. `FailureLog` is capped at 256 and carries `dropped`, because a list that has lost entries and does not say so is the defect this type exists to fix.
- Answers are **counted, not listed**: `worth_reporting()` filters them out of the per-entry `!` lines and `absent_by_source()` prints the breakdown, so ten absent AlphaFold models do not bury one real rejection.

The report is **byte-identical** to the pre-change binary; all of this is stderr.

### `OQ-21`'s framework half: no framework

Three questions have ever been asked of this output — is the run hung, how much of it was live, and what failed. All three are now answered by typed records on the instrument. A span tree would have recorded all three and surfaced none of them, because **nothing consumes it**, which is `D-051`'s finding restated: the missing thing was never a framework, it was a reader.

**Reverses if:** a second consumer appears that is not a human reading stderr — a CI gate or a dashboard — at which point a schema and a stream earn their dependency. Or if `FAILURE_LOG_CAPACITY` starts truncating in normal use, which would mean the failure population is large enough to deserve aggregation rather than a list.

---

## D-053 — The extraction route re-measured under `D-048`'s schema: zero false positives again, and the new field costs three usable rows
**2026-11-06 · Status: active · Pays the measurement `D-048` owed; opens `OQ-23`**

`D-048` added `system` and `condition` as required schema fields, which invalidated all 40 of `D-045`'s cached readings, and recorded that re-measuring "costs ~$0.61 and has not been done". Done now: 40 of 40 gold rows, `claude-opus-5-5` at effort `high`.

|  | `D-045` (pre-`D-048` prompt) | this run |
|---|---|---|
| proposed | 14 = 9 agreed + 4 alternate + 1 disagreed | **11** = 6 agreed + 3 alternate + 2 disagreed |
| **false positives** | **0 of 22 wrong rows** | **0 of 22 wrong rows** |
| precision, this row | 64.3% | **54.5%** |
| precision, true reading | 92.9% | **81.8%** |
| measurand right | 5 of 5 | **100%** of checkable |
| usable rows missed | 4 | **7** |

**The headline is that the headline held.** The route declined all 22 wrong rows for the second time, independently, under a changed prompt — so `D-041`'s five error classes are still each zero, and the property the project actually depends on is the one that reproduced. Measurand accuracy also held at 100%.

**Precision fell, and not because the route got anything wrong.** Proposed volume dropped 14 → 11 while the two `NEEDS A HUMAN` rows stayed, so a smaller denominator carried the same numerator of disagreements. Nothing moved from correct to incorrect; rows moved from proposed to declined.

**The cost is attributable by reading, not by the delta.** Three rows — 12, 13 and 37 — are declined **solely** because the article states a magnitude and never names the system it was measured in (rule 7, new in `D-048`). Rows 11, 15 and 22 cite rule 7 alongside `D-043`'s rule 4, and row 30 cites rule 4 alone. That is exactly the +3 misses, and it is the only mechanism in the per-row reasons that did not exist in the old prompt.

**Those three refusals are correct, and the gold set cannot score them that way.** `MeasuredEffect::context` is required and non-empty, so a magnitude with no stated system has nothing honest to go in it — refusing is the contract working. But `verdict: usable` is the **quadruple** (agent, gene, magnitude, direction) and says nothing about a system, so the gold set counts a correct refusal as a miss. This is precisely the gap `D-045` found on the condition axis and closed by adding `condition` and hand-verified `alternates`; the same move is owed for `system`, and until it is made, **recall against this gold set is a floor and not a rate.** Opened as `OQ-23`.

**`D-048`'s reversal clause is not triggered.** It said to reverse if the run "scores materially worse … in which case the two new fields are costing the model accuracy on the fields that were already right". Measured: they are not. Measurand is 100%, false positives are 0, and every lost row is an abstention. The fields cost volume, which is the trade `D-048` argued for.

**Row 21 reproduced, which makes it a finding rather than noise.** `D-045` called it "the only unexplained error, which at n=1 says nothing about its class". Both runs pick the article's ~2-fold preliminary n=3 value over the n=12 replication the gold row quotes. Two independent runs choosing the same superseded number is a real failure mode: the route has no way to tell which of two magnitudes for one experiment supersedes the other, and nothing in the schema asks. Row 24 is the second disagreement (gold 2.0x, proposed 1.58x, one of three dose levels).

**Caveats that bound all of this.** One run on one cache date, as was `D-045` — these are two point estimates, not two rates, and a difference of three rows between them is not safely attributable to the schema on the aggregates alone. The attribution above rests on the per-row refusal reasons, which name the rule. Cost was not instrumented; `D-045`'s comparable run was ~$0.61.

**Reverses if:** adding `system` to the gold set shows those three refusals were wrong — that the articles do name a system the route missed — which would make this a retrieval or reading defect rather than a contract working. Or if row 21's class grows once more rows carry superseded values, which would argue for asking the model which of several magnitudes is the authoritative one rather than for a stricter field.

---

## D-052 — `bench run --live` says what it is doing, and how much of it was live
**2026-11-06 · Status: active · Closes `OQ-21`'s no-dependency half; the framework half stays open**

`OQ-21` asked what runtime observability is *for* before reaching for `tracing`. Two questions have each cost real time here, and both are answerable without a dependency.

**Is a long run working or hung?** A live benchmark arm prints one line — `redundancy: 35108 paralog pairs loaded` — then nothing for one to two hours. The available instruments, used today: count files in `.dr-cache`, read `/proc/<pid>` for CPU time, list open sockets. `D-032`'s fully-cold run was diagnosed that way, and on 2026-11-06 **a perfectly healthy run was reported as "stalled on I/O" on the strength of a mistyped `find -newermt`**, before the cache timestamps showed a write every 2.8 seconds. The diagnosis was wrong because the instrument was wrong.

**How much of a figure was live?** `D-032`'s rule is that a cross-date comparison measures retrieval drift and code change together, so judging whether a comparison is clean needs the cache-hit share. `CachedResponse::from_cache` has carried the per-request answer since the cache was written; nothing aggregated it.

### What shipped

`Fetcher` carries `Arc<Traffic>` — three atomic counters, incremented on both the GET and POST paths, read as a `TrafficCounts` snapshot. Atomic and shared because a `Fetcher` is passed by reference through all three layers and a run has nowhere else to put this.

`TrafficCounts::since` makes a per-entry figure a difference of two readings, saturating so a reading taken out of order reports zero rather than a wrapped `u64`. `cache_hit_rate()` returns `Option`: `None` for a stage that made no request, because `D-023`'s rule applies to a rate as much as to a score — a run that never asked is not a run whose cache missed everything, and a report must not print "0% cached" for the first.

A live failure increments **both** `live_fetches` and `failures`, because "we tried and could not" is a different claim from "we did not try" — the distinction `FetchError::Unavailable { attempts }` already exists to carry.

`bench run --live` prints a line per entry before and after, with elapsed time and that entry's traffic, then a run total. **All of it on stderr**, so a redirected report is unchanged — verified by diffing the offline arm's stdout against the pre-change binary's, byte-identical.

### What this is not

**Not a provenance trace** (`D-051`): these counters are attached to no claim and are not persisted. They are an operator's instrument and they belong to the run, not to the evidence. They say what this process did, not what exists.

**The framework half of `OQ-21` stays open.** A structured event stream with a schema and a consumer is a different artifact from a progress line a human watches, and it still wants a decision before earning a dependency in the main pipeline. What changed is that the case which was actually costing time is now covered for free, so that decision can be made on its merits rather than under pressure.

**Reverses if:** the counters start being quoted as evidence about a source rather than about a run.

---

## D-051 — The span tree is not the provenance trace, and there is no span tree
**2026-11-06 · Status: active · Withdraws a claim in `CLAUDE.md` and `ARCHITECTURE.md`; opens `OQ-21`**

Two documents said this:

> `tracing` spans are the provenance trace; structure them accordingly. — `CLAUDE.md`, Working conventions
>
> `tracing` with structured spans (the span tree *is* the provenance trace) — `ARCHITECTURE.md` §8 stack table

**No crate in this workspace has ever depended on `tracing`.** Found by writing a `tracing::warn!` in `D-049` and watching it fail to compile. Nothing configures a subscriber either, so even with the dependency a warning would have gone nowhere — which is indistinguishable from no warning, and is `D-035`'s shape: an outcome that never reaches the reader.

The claim is also wrong on the concept, which is the more important half, because an unimplemented plan invites someone to implement it.

**Provenance in this project is carried by types and by the cache:**

- `dr_core::provenance::Provenance` is a field on every claim — `Primary { pmid, locus }`, `Database`, `Computed`, `Inferred` — and invariant 2 is the rule that a tier cannot be promoted. *"A claim's tier travels with it into the score."*
- Invariant 4's `(source, query, date)` cache is what makes a case reproducible and auditable months later, which is the stated requirement.

A span tree is none of that. It is **not attached to a claim**, so a reader auditing one emitted candidate cannot get from the claim to the span. It is **not persisted**, so it does not survive to the report an auditor actually reads. And a log is not addressed by the data model, so nothing enforces a relationship between a span and the evidence it supposedly justifies — exactly the property invariants 2 and 4 exist to guarantee structurally.

So: provenance travels in the typed data. Diagnostics travel on the report types, where `AbstentionStage`, `SlotTally`, `GeneVocabularyBasis` and `ExtractionFunnel` already put them, because that is where a reader looks and because they are then in the emitted JSON.

### What is genuinely missing, and it is a different thing

**Runtime observability.** A live benchmark run prints essentially nothing until it finishes: the `D-048` A/B arm emitted one line — `redundancy: 35108 paralog pairs loaded` — and then ran silently for an hour. There is no way to tell a slow run from a hung one, which entry is in flight, or how much of a run is cache hits versus live fetches. That has cost real time in this project already (`D-032`'s cold-run surprise, and every "is it still going?" check).

Opened as `OQ-21` rather than built here, because it needs a dependency in the main pipeline and a decision about what the output is for — a progress line a human watches is not the same artifact as a structured event stream, and the second one wants a schema. **Do not reach for `tracing` as though the decision were already made by the sentence this record withdraws.**

**Reverses if:** someone builds an evidence store (`OQ-7`) whose rows reference span ids, which would make a span addressable by a claim and therefore part of the provenance chain in a way a log is not. That is a real design, and it is not what either document described.

---

## D-050 — The extraction funnel was computed and discarded
**2026-11-06 · Status: active · Fixes a defect `D-048` introduced; twelfth instance of a known class**

`crate::extract::PairReadings` was built to carry the stages behind a reading — papers whose full text parsed, sentences about the pair, sentences attempted, which rule refused each rejection, sentences that could not be read at all. Its own doc comment says why: *"a zero from a retrieval that never ran looks exactly like a zero about the world, so a caller has to be able to tell 'no paper had full text' from 'every sentence was refused'."*

`read_retrieved_papers` then did `for r in readings.readings` and dropped every other field.

So the report could say a target had no extracted effect size and a reader could not tell whether that meant the literature is silent, no paper had full text, no compound resolved, or there was simply no credential. **This is the class this repository keeps finding — a check that ran and whose outcome never reached the reader** — and it is the twelfth instance: `D-028`, `D-031` through `D-035`, `D-038`, `D-039`, `D-041`, `D-042`, `D-044`, and this. Writing the type that exists to prevent it did not prevent it.

### What shipped

`ExtractionFunnel` rides on `TargetCompoundReport` and replaces `D-049`'s standalone `extraction_vocabulary` field, so the vocabulary and the stages it fed are one object rather than two that are always set together. Read top to bottom, each stage is the next one's denominator.

Two derived answers, because a count a reader has to interpret is half a report (`D-042`):

- `why_no_reading()` names **the stage that emptied**. The same visible outcome — no reading — has six causes and they are not interchangeable: the route was off, the vocabulary cannot match how a paper writes the gene (`D-049`), no compound survived the direction filter, none resolved to a MeSH id (invariant 7), no full text parsed, no sentence about the pair carried a magnitude, or every sentence was read and refused. **Only the last two are claims about the papers.**
- `zero_is_about_the_literature()` is `D-046`'s rule as a predicate: false when nothing ran, when any sentence went unread, or when the vocabulary was symbols-only. The report prints an explicit note when it is false, so an absence cannot be quoted as a finding.

Refusals are counted **per rule** rather than listed, which is `D-042`'s lesson: a flat list whose first element gets quoted explained clozapine's Slot 4 failure with the one match held not to be a hazard.

### What the funnel found on its first real run

`dr --extract --structures ... --redundancy ... layer2 run cases/adss1.yaml`, 2026-11-06, no credential:

```
vocabulary HGNC record for ADSS2 (3 names) | 5 compound(s), 0 unresolved
| 5 paper(s) read | 2 statement(s) about a pair | 0 read by the model
| 0 verified | 2 unread
```

**Two magnitude-bearing sentences about a pair on this anchor, where `D-046` measured zero.** That is not a contradiction and it is worth stating precisely: `D-046` probed three *named* pairs — allopurinol → CDKL2, metformin → ADSS2, metformin → ADSS1 — and found 0 magnitude-bearing sentences for each. Engine L considers every compound the direction filter leaves, five here, so these two sentences belong to a pair `D-046` never tested.

**Both are unread, so nothing is known about what they say.** They may be refused by any of the ten rules; `D-041`'s five error classes are each a live possibility. What the funnel establishes is narrower and still useful: on this anchor the extraction route **has something to read**, which the `D-046` probe could not have told us because it asked about three pairs rather than the engine's candidate set. Whether `D-049`'s wider vocabulary is what surfaced them is **not** tested — that needs the pre-`D-049` binary on the same cache date.

This is also the first concrete thing the ~$0.61 credential would buy beyond re-measuring the gold set.

**Reverses if:** nothing. A funnel that reaches the reader is strictly better than a count that does not. The figures it prints are subject to the same caveat as everything in `OQ-13`: unread is not absent.

---

## D-049 — Engine L selected sentences with a vocabulary `D-046` had already measured as insufficient
**2026-11-06 · Status: active · Closes the gap `D-048` shipped with**

`D-048` wired extraction into Engine L and recorded a known weakness: the extraction stage built its `GeneVocabulary` from the target's accession plus `query_symbols()`, while `dr extract probe` builds one from a whole HGNC record. That is not a difference in thoroughness. It is the exact pair `D-046` had already measured as selecting **nothing** on the one paper in this project that carries a known answer.

PMID 22028826 reports nabumetone raising utrophin. Every body passage tags the **mouse** ortholog, so selecting by the human NCBI accession finds no mention; the text writes "utrophin", so selecting by the symbol `UTRN` finds none either. `D-046` found both defects with a positive control and fixed them *in the probe*. `D-048` then shipped a production path with the same two inputs.

So the extraction route would have missed exactly the papers the probe was built to find, and **the miss would have looked like a literature reporting no effect sizes** — the failure mode `D-046` exists to warn about, reproduced one layer over.

### Measured, over the cached HGNC records for the genes this project turns on

| target | names before | names after | what was gained |
|---|---|---|---|
| CDKL2 | 1 | **4** | `cyclin dependent kinase like 2`, `KKIAMRE`, `p56` |
| CDKL5 | 1 | **5** | `cyclin dependent kinase like 5`, `STK9`, `EIEE2`, `CFAP247` |
| UTRN | 1 | **5** | **`utrophin`**, `DRP1`, `DRP`, `DMDL` |
| ADSS2 | 2 | **3** | `adenylosuccinate synthase 2` |

These are not hypothetical spellings. `STK9` is CDKL5's symbol in any paper before the 2003 rename, `KKIAMRE` is how CDKL2 was named in the kinase literature, and `utrophin` is the word the one paper with a known answer actually uses. `D-046` separately measured the retrieval side of the same point: metformin + `ADSS2` returns 1 record and metformin + "adenylosuccinate synthase" returns 30.

`gene_vocabulary` is now the one builder, reads the same HGNC record the probe reads, and is used by both. When the pipeline and the probe disagree about a funnel, it should be because the code differs and not because they were asking about different genes.

### The basis is reported, because a thin vocabulary produces a zero

`GeneVocabularyBasis` has three states and travels on `TargetCompoundReport`:

- `HgncRecord { symbol, names }` — what the probe uses.
- `SymbolsOnly { names }` — HGNC returned no record. The report prints a warning naming it, because **a zero here is a claim about our words, not about the literature.**
- `NoPapersRead` — the extraction route was off, which is the default. Deliberately *not* folded into `SymbolsOnly`: `D-023`'s rule is that "we did not look" and "we looked with the wrong words" are different claims, and a reader must not have to guess which produced a zero.

It travels on the report rather than through a log because **nothing in this workspace configures a `tracing` subscriber.** `CLAUDE.md` names `tracing` as the provenance trace and no crate depends on it; a warning routed there would go nowhere, which is indistinguishable from no warning. Adding the dependency to carry one line was the wrong trade, and that gap is worth recording separately.

### What this does not fix

`GeneVocabulary::match_of` compares the **whole** mention against the name list, which is invariant 6's rule and must stay. So a paper writing "adenylosuccinate synthase" — without the `2` HGNC's approved name carries — still selects nothing, and a paper writing "utrophin protein" as one mention does not match `utrophin`. The fix closes the symbol-versus-name gap; it does not make selection robust to how a sentence truncates or qualifies a name, and **the answer to that is not a substring test.** `D-046`'s habit applies: run a positive control before believing a zero.

Also unchanged: the vocabulary only matters under `--extract`, which is off by default, so no benchmark figure moves.

**Reverses if:** a measured extraction run shows the wider vocabulary admitting sentences about the wrong gene. That is what `GeneMatch` is for — it reports whether a selection rested on the accession or on a sanctioned name, so the two populations can be counted apart rather than argued about.

---

## D-048 — An effect size names the experiment it came from, and extraction reaches Slot 2
**2026-11-06 · Status: active · Closes `OQ-13`'s wiring gap; opens nothing; withdraws a `CLAUDE.md` claim about free re-scoring**

Three things, found by trying to connect `D-045`'s extraction route to the slot it was built for.

### 1. A magnitude was ambiguous between contradictory true values

`D-041` established that the same compound and gene honestly report several magnitudes and made `Measurand` a required argument, because 1.8x (mRNA), 1.2x (protein) and 3.5x (promoter reporter) are three right answers to three different questions. `D-045` then found a **second axis** by running the route: experimental condition — dose, duration, molecular form, figure panel — along which one *(compound, gene, measurand)* triple also reports several true magnitudes. Four of its five scored disagreements were a correct reading of a different experiment, which is the whole gap between that route's **64.3%** precision against the hand-read row and **92.9%** as a true reading of the article.

The gold set gained a `condition` per reading and hand-verified `alternates`. Nothing in the code did, so the pipeline still could not say which of two true numbers a Slot 2 fill was.

**Measured over the gold set's hand-read labels** (`GoldSet::condition_coverage`, offline and deterministic, pinned in `crates/bench/tests/the_gold_set_records_which_experiment_each_reading_belongs_to.rs`):

| | count |
|---|---|
| rows whose reading records its experiment | 5 of 40 |
| rows the article reports more than once for the same pair | 4 |
| alternates in total | 4 |
| **alternates carrying the same measurand as their row, differing only by condition** | **3** |

That last row is the finding. Three of the four rival readings are **not separable by `Measurand` and not separable by `context`** — both are a protein, in the same cell line, at the same dose. PMID 37545508 is the clean case: GL26 glioma cells, temozolomide, 48 h, one panel, and the article reports phosphorylated NKCC1 and total NKCC1 separately. Both readings are right. Before this record the pipeline could emit either and say the same thing about both.

`dr_core::evidence::ExperimentalCondition` is now a required argument of `MeasuredEffect::new`, with two states. `D-045`'s second axis is `D-041`'s argument one axis over, so it gets `D-043`'s mechanism.

### Reported, never gated — and that is measured, not preferred

`Measurand::Unspecified` blocks Slot 2. `ExperimentalCondition::Unstated` does **not**, and the reason is in the repository rather than in taste: **both `CURATED_LITERATURE_MEASUREMENTS` rows were entered without their conditions, and neither paper is in this repository.** Writing a dose there now would be inventing one. Gating on a stated condition would therefore withdraw the ADSS1 anchor's emission for want of a field nobody had re-read — not for want of evidence. (This record said "both anchor emissions"; `D-057` corrects that to one, since `ScreenEntry` has always stated its own condition. The decision stands and its cost was overstated.) `D-044`'s `EvidenceCeiling` is the precedent: it labels and does not withhold.

So the gap is reported instead, and a test asserts it stays visible (`the_anchors_do_not_record_their_conditions_and_still_fill_slot_two`). **It is worth closing: the metformin row carries the ADSS1 anchor's emission, neither row records which experiment produced it, and as of `D-057` neither row has a source in this repository at all.** `ScreenEntry`, by contrast, has carried `dose: "10 uM"` and `timepoint: "24 h"` since it was written — the data was there and reached the report without reaching the effect, which is `D-044`(c)'s shape again.

### 2. Engine L's Slot 2 had exactly one source and it was a hard-coded table

`crates/layer2/src/literature.rs` produced a `MeasuredEffect` **only** from the two compiled-in anchor papers. Every other retrieved paper took a branch returning `None` — which is `OQ-13`'s "1,194 of 1,242 candidates failed Slot 2 with N paper(s) but no extracted fold change". Meanwhile `D-045`'s route ran, scored 0 false positives on 22 of 22 wrong rows, and was consumed by nothing but its own bench scorer. `VerifiedReading` dead-ended in `crates/bench/src/extract_gold.rs`.

`VerifiedReading::to_measured_effect` is the join. It takes the compound and the `GeneRef` as **arguments** rather than reading them off the model's answer, because invariants 3 and 7 are the caller's to satisfy and a verbatim mention is a name, not an accession. `Levels` is `NotAvailable`: the article states a ratio and not what it was a ratio of (`D-044`), and extraction is not where that comes from.

Two refusals are worth naming:

- **A reading that opposes the route is refused, not re-signed.** The curated branch signs its magnitude to the direction being scored (`log2_fold_change.abs()` for `Up`). Doing that to an extracted reading would turn a measured decrease into a fabricated increase — `D-033`'s exact shape, a number reaching a field that means something else. `Slot2Refusal::DirectionOpposesTheRoute` carries both directions so the report can say the article disagrees with the route.
- **Several readings of one pair are the normal case and they are not interchangeable.** The fill prefers the measurand reaching closest to the product working, breaking ties on magnitude, so the emitted number does not depend on retrieval order.

**One defect found by writing the extraction stage.** `read_retrieved_papers` first asked each relation for the partner of the *canonical* symbol. `Relation::other_endpoint` returns `source` whenever `source` is not the handle queried, so a relation retrieved under the pre-rename symbol `ADSS` with `@GENE_ADSS` as its source hands back the **gene** when asked about `@GENE_ADSS2`; the `@CHEMICAL_` prefix test then drops the pair silently. `D-008`'s symbol history as a false negative that looks like a literature with no compounds in it. Fixed by using the matched symbol the retrieval tuple already carries, which is what `evaluate_literature_relations` had always done, and pinned by `a_relation_retrieved_under_a_renamed_symbol_still_finds_its_compound`. It never shipped, and it is recorded because this is the fourth time in this project that the pre-rename symbol has broken something in a way no error reports.

**The route is off by default.** `ExtractionRoute::Off` is a required argument of `run_for_target`, `dr_layer2::run_live_case` and `dr_layer3::run_live_case` — not a `Layer2Config` field — for `D-028`'s reason verbatim: a run mode that reaches some callers and not others reports different answers for the same case without saying so. `--extract` turns it on. With it off, Engine L behaves exactly as before, which is what keeps every benchmark figure in this repository valid, and a test asserts it (`with_no_readings_slot_two_is_unfilled_exactly_as_before`).

### 3. The documented free re-score had expired, and nobody had re-read it

`CLAUDE.md` said: *"Re-scoring the 2026-11-04 run. No credential and no cost: a reading already cached is the answer."* **That was true on 2026-11-04 and false from 2026-11-05.** The extraction cache key is `CacheKey::today`, `Cache::get` is a single exact `(source, query, date)` path lookup, and all 40 readings live under `.dr-cache/other-anthropic-extraction/2026-11-04/`. Run on 2026-11-06, `dr extract score --verbose` reports **40 of 40 rows "not attempted"** while the readings sit on disk. The `2026-11-06` directory does not exist, so no request body could have hit it — this is the date, not any change to the prompt.

`extract_as_of` and `dr extract score --as-of YYYY-MM-DD` fix it. **This is not `D-029`'s rejected stale-cache fallback:** nothing is served from another date unless a caller names that date, so a miss is still a miss and a run never silently reads around an outage. Two keys, and the difference is invariant 4 — the read may be directed at an earlier date because *a reading is immutable* (same prompt, same passage, same model, same answer), and the **write is always today**, so `--as-of` can never back-date a fresh answer into a run it was not part of.

The general version of the defect is not fixed and should not be fixed casually: every source uses `CacheKey::today`, so this is how the cache behaves everywhere, and `CLAUDE.md`'s "a re-run reports the original query date, not today's" holds only within the day. For a live external source the date is the point (invariant 4); for an immutable model reading it is not. Only the extraction source is changed here.

### What this cost

**The schema change invalidates the `D-045` readings.** `system` and `condition` are new required fields and the cache key is the whole request body, so the 40 cached readings miss by construction — which `--as-of` cannot recover, because the body differs rather than the date. **Re-measuring the route under this contract costs ~$0.61 and has not been done**; there is no `ANTHROPIC_API_KEY` in this environment. `D-045`'s figures stand as a record of the pre-`D-048` prompt and are not reproducible against the current one.

That trade was made deliberately: without a model-supplied `system` there is nothing honest to put in `MeasuredEffect::context`, which is required and non-empty, and a section label is not a cell line. So the wiring in part 2 is impossible without the schema change. `Rejection::SystemNotStated` is the new blocking state — a magnitude with nowhere to put it is not a usable effect size — and unlike a missing condition it is refused rather than reported.

### What did not change

- **No metric can move**, and the argument is structural rather than a run. The route is off unless a caller asks, and `with_no_readings_slot_two_is_unfilled_exactly_as_before` asserts Engine L's behaviour with no readings. The condition is **never read by a gate**: all six non-test readers are a report line, a CSV cell or the accessor, and `the_condition_changes_nothing_a_gate_decides` asserts the property instead of the audit, since an audit goes stale (`D-039`). 454 tests pass, clippy and fmt clean.
- **The live anchor arm reproduces** (2026-11-06): 2 of 2 ran, 0 failed, **recall @1 50.0%, MRR 0.500**, Allopurinol emitted #1 on CDKL5 and Metformin on ADSS1. Neither anchor emission was withdrawn by making the condition required, which is what the "reported, never gated" decision above had to deliver. The CDKL5 anchor's Slot 2 now prints `condition: 10 uM, 24 h` from `ScreenEntry`'s own fields, and the ADSS1 literature fills print `condition not stated`.
- **Measured by controlled A/B, and nothing moved** (2026-11-06). Two live runs of the 32-entry generated set against **one cache date with only the binary differing** (`D-032`'s requirement): arm A pre-`D-048` at `1219337`, arm B carrying `D-048`, `D-049` and `D-050`. **All 31 shared entry reports are byte-identical**, and so is every metric the A/B exists to test — recall **@1 0.0%, MRR 0.000**, negatives **19 scored / 19 rejected / 0 false positives**, **0** unlabelled emissions, **100%** abstention, Slot 2 and Slot 3 each unfilled on every eligible candidate. The structural argument above is now a measurement.
- **The one difference is a host outage and not this change.** BM-M020 failed in arm A — `api.fda.gov` returned 500 on `openfda.generic_name:"PROLINE"` after all 4 `D-029` attempts — and ran in arm B, which moves entries ran 15 to 16, failed 1 to 0, all-withheld 10 to 11, positives scored 12 to 13 and coverage 33.7% to 34.8% (30 to 31 of 89 pairs). Every one of those is the arithmetic of one entry entering the denominator. The same query returns **200** on re-send, so it is `D-029`'s weather, and it moved toward arm B because arm B inherits the cache arm A spent 1 h 52 m warming — the direction the design predicted, which is why coverage is read before any metric here. Arm A 1 h 52 m, arm B 4 m 39 s.
- **`D-051` and `D-052` change no report either.** Arm B's binary predates both; re-running the same set on current `main` against the same cache is **byte-identical to arm B**.
- `Measurand`'s gate, `Levels`' gate, the approval gate and all four slots are untouched.
- Slot 2 and Slot 3 are still jointly unfilled on 449 of 449 eligible candidates in the generated set (`D-037`), so **this does not move emissions from 0**. `OQ-14` is unaffected and is still a data-acquisition problem.

**Reverses if:** a re-measured run under this schema scores materially worse than `D-045`'s 64.3%/92.9% — in which case the two new fields are costing the model accuracy on the fields that were already right, and they should be asked for in a second call instead. Or if the condition axis turns out to be narrower than 3 of 4 alternates once the gold set grows, which `most_alternate_readings_are_separated_only_by_their_condition` will catch.

---

## D-047 — A composite is an interval, not a number, and that is what makes two candidates comparable
**2026-11-05 · Status: active · Resolves `OQ-12`, corrects `D-030`'s reading of its own measurement**

`composite_score` was a weighted mean over whichever of the seven dimensions happened to be scored. Unscored dimensions left the denominator rather than entering it as zeros, which was the right call against fabricating a measurement — and it made the figure useless for the one thing it was used for. Two candidates measured on different subsets have means over different denominators, so the numbers are not comparable; worse, they are comparable in a direction. Scoring a dimension and getting a low value pulls the mean down. Never scoring it leaves the mean at the average of the rest. **The candidate investigated hardest loses to the one nobody looked at.**

### The arithmetic, on the anchor's own numbers

`D-030` measured this happening and read it as a result. Reproduced exactly on the 2026-11-05 reading, in the computed-evidence-only arm:

| CDKL2, computed evidence only | point estimate | floor | ceiling | interval width |
|---|---|---|---|---|
| as scored, `knockout_phenotype_overlap` = 0.125 | 0.5423 | 0.3254 | 0.7254 | 0.400 |
| with that measurement **forgotten** | **0.6258** | **0.3129** | 0.8129 | 0.500 |

Forgetting a measurement raises the printed score by **0.083** while the floor **falls** by 0.013 and a fifth more of the scale goes unknown. The evidence got strictly weaker and the number went up. That is not a scoring preference to be argued about; it is the figure moving opposite to the thing it claims to summarise.

### The fix: bound it instead of averaging around it

The quantity a reader wants is the weighted mean over **all seven** dimensions. When a dimension is unscored that quantity is unknown, and what is knowable is the interval it must lie in — the unscored weight contributes `0.0` at the floor and `1.0` at the ceiling. `CompositeScore` is that interval, and both bounds divide by the whole weight vector, which is the whole point: it is what makes two candidates with different dimensions measured comparable at all.

The three options `OQ-12` recorded are all rejected, and none of them is this one. Scoring against the full vector so unmeasured dimensions cost their weight is the floor alone, and it punishes sparse data exactly as feared. Refusing to compare candidates at different `scored_count` is the ceiling-floor test with the answer always "refuse". Imputing a prior per dimension is fabrication, barred by invariant 5's spirit. **The interval is none of those: it reports what is known and what is not, in the same units, and the comparison falls out of it.**

Two properties make it a ranking instrument rather than a pair of numbers, and both are pinned by tests:

- **Measuring a dimension can only narrow the interval.** For every dimension and every value it could return, the floor moves up or stays and the ceiling moves down or stays, and the width shrinks by exactly that dimension's weight. So there is no value a new measurement could take that lowers a candidate's floor or widens its interval. `OQ-12` is resolved in the strong sense: being investigated cannot hurt a candidate, whatever the investigation finds.
- **An order is a finding only when the higher candidate's floor clears the lower one's ceiling.** `RankDecision::Decided` carries that margin; anything else, an exact tie included, is `Undecided` with the overlap. This is a partial order, so some pairs are not ordered, which is the honest state of the evidence and not a weakness of the report.

`point_estimate()` survives as what it always was — the mean over the scored subset, which is where the composite lands *if* the unscored dimensions resemble the scored ones. It is an assumption, it is still Slot 1's `Confidence` and the sort key, and it is now labelled as an assumption everywhere it is printed. The sort key does not change, so the emitted ordering and `bench/ablation/dimension_ablation.py`'s self-check are untouched: what changes is that the report says which positions in that order are findings.

### What it says about the CDKL5 anchor

| | point | interval | unmeasured |
|---|---|---|---|
| CDKL2 | 0.653 | [0.588, 0.688] | 10% |
| CDKL1 | 0.606 | [0.484, 0.684] | 20% |
| CDK5 | 0.486 | [0.437, 0.537] | 10% |

**CDKL2's first place is decided against 24 of its 25 rivals and contested by exactly one, CDKL1.** That is a stronger positive statement about the anchor than this repo has ever been able to make — the old figure supported no statement at all about whether 0.653 beating 0.486 was a finding — and it is simultaneously a sharper negative one, because the single contested pair is the single pair that matters.

The contested pair's coverage differs on **exactly one** dimension: `knockout_phenotype_overlap`, measured 0.125 for CDKL2 and unscored for CDKL1, which has no mouse knockout phenotype classes in Open Targets. Both are missing `functional_redundancy` (`D-024`: the AbbVie screen reads out proliferation, which is silent on neuronal function). **Measuring CDKL1's knockout phenotype overlap would not settle it**: the value would have to come back at or below **0.034** for CDKL2's floor to clear CDKL1's ceiling, which is far under every score in either vector — under CDKL2's own 0.125 on that very dimension. It takes dimension 7 on both genes, which is `OQ-9`'s assay.

### `D-030`'s conclusion does not survive, and the replacement is more useful

`D-030` concluded that §9's criterion — *"CDKL5 input ranks CDKL2 top paralog on computed evidence rather than cited evidence"* — is **measured and not met**, on CDKL1 0.5837 beating CDKL2 0.5423. Those figures reproduce. The comparison does not: the two intervals are [0.3794, 0.7294] and [0.3254, 0.7254], **overlapping by 0.346**, a third of the scale, and in that arm the leader's lead is contested by 22 of 25 rivals. Removing each candidate's cited dimensions removes so much coverage that the ablation orders almost nothing.

So the criterion is **not decidable by this instrument**, which is a different claim from not met and a more actionable one. `D-030`'s operative conclusions stand untouched: the dimension that would settle CDKL5 is 7, it needs an experiment rather than a download, ADSS1 cannot exercise the criterion at all (ADSS2 is 0.791, [0.712, 0.812], decided in a field of one), and **weights must not be tuned until a preferred candidate wins.** What is withdrawn is the sentence that the criterion was tested and failed.

### Collateral: two more numbers that were not what they looked like

- **`composite_score()` returned `0.0` when nothing was scored**, which reads as a paralog measured at the floor on all seven dimensions. `CompositeScore::NothingMeasured` has no point estimate and the interval `[0, 1]`. `D-023`'s rule one layer up: a zero from a measurement never taken is indistinguishable from a zero about the world. Unreachable through `score_paralog`, which scores dimension 1 unconditionally from the Compara homology it requires as an argument — so this is a type closing a hole rather than a bug being fixed.
- **Layer 1's residual-allele route carries a hard-coded `0.75` or `0.55` in the same `composite_score` field, and the same sorted list, as a dimension mean.** It is not a mean of anything; it lands on `[0, 1]` by coincidence. `CompositeScore::NotApplicable` bounds to the whole range, so that route is never `Decided` against a paralog in either direction, which is correct: a route prior and a seven-dimension mean are not the same quantity and the instrument must not claim to order them.

**Why it matters beyond the anchors:** every ranking this system produces compares candidates at different `scored_count`. `CLAUDE.md` has carried the instruction "never compare two candidates at different counts without checking this" since `D-030`, which is advice a reader has to remember. It is now arithmetic a reader cannot bypass.

**Reverses if:** someone finds a case where a decided order is wrong — which would mean a dimension's score is outside `[0, 1]` or the weights no longer sum to 1.0, both of which are tested — or if the partial order proves too weak to act on and a *stated, recorded* tie-break is preferred to an honest "undecided". Note what would not reverse it: a run where many pairs come back undecided. That is the instrument reporting sparse coverage, and the fix is coverage.

---

## D-046 — Neither anchor's Slot 2 is in the literature, and the control is what makes that a result
**2026-11-04 · Status: active**

`D-045` measured how well the route reads a passage someone already found. This asks the prior question for the two anchors: **does a paper report allopurinol changing CDKL2, or metformin changing ADSS1/ADSS2, by a stated amount?** Nothing in this repo had ever checked. Both anchors' Slot 2 comes from a hand-entered screen or paper that `--no-curated` withholds (`D-044`), so if no such paper exists the blinded arm cannot exceed 0% recall however good extraction becomes — and `OQ-13`'s value is about unseen cases rather than reproducing the two known answers.

`dr extract probe --chemical X --gene Y` answers it as a funnel, offline-reproducible and needing no credential for the stages below.

### Measured

Two retrieval routes, every section, same cache date:

| pair | records | full text read | magnitude sentences | **about this pair** |
|---|---|---|---|---|
| nabumetone → UTRN (**control**) | 12 | 12 | 175 | **6** |
| allopurinol → CDKL2 | 10 | 9 | 65 | **0** |
| metformin → ADSS2 | 12 | 11 | 81 | **0** |
| metformin → ADSS1 | 10 | 10 | 77 | **0** |

**Neither anchor is recoverable from literature today, and the funnel says which stage is empty.** It is not retrieval: papers naming both terms exist and their full text was fetched and parsed. It is not extraction: the model is never reached, because no sentence survives selection. **It is reporting** — of the 65, 81 and 77 magnitude-bearing sentences in those papers, none names the compound by its MeSH id together with the gene by its accession or any name HGNC lists for it. Restricting to sections that can report a result gives the same zeros; so does `--all-sections`, so it is not a section artifact.

**The control is the whole argument.** The same binary, the same day, the same cache and the same code path finds 6 candidate sentences for nabumetone → UTRN, including the known 1.8-fold (mRNA) and 1.2-fold (protein). Without it these zeros would be worth nothing: this project has already published a confident conclusion drawn from a retrieval that silently returned nothing (`D-023`, `D-040`, `D-041`), and a zero from an untested probe is indistinguishable from a zero about the world.

### Two defects the control caught, both of which would have produced a false negative

**1. `EntityId::chemical` lower-cased its argument, so no chemical relation query could ever match.** PubTator's handles are case-sensitive and its casing is not predictable from the name: `@CHEMICAL_Nabumetone` returns PMID 22028826 and `@CHEMICAL_nabumetone` returns **a 200 with an empty result list**. The first run of the probe reported "0 records" for the known-answer pair. Chemical handles are now obtained from the API's own answer (`EntityHit::entity_id`) and the constructor is `chemical_in_pubtator_casing`, which carries the string through verbatim. A unit test had pinned the defect by asserting the lower-cased handle. **The pipeline was not affected** — only this probe and one test construct a chemical handle; Engine L uses `EntityId::gene`, and HGNC symbols are upper-case by definition.

**2. Selecting result sentences by the gene's human accession finds none of them, because the body tags the ortholog.** PMID 22028826 annotates human `UTRN` (7402) in its **title** and *mouse* utrophin (22288) in every body passage, because the experiments are in C2C12 cells and mdx mice. It also writes "utrophin" throughout and never "UTRN". So an accession-only match returns nothing on the one paper that carries the answer, and a symbol-string match returns nothing either. `GeneVocabulary` is built from one HGNC record — approved symbol, approved **name**, `prev_symbol` (`D-008`) and aliases, plus the human NCBI id — and `GeneMatch` reports whether a sentence matched on the accession or on a sanctioned name, the same two-tier shape `Grounding` already uses. All 6 control sentences match on the name tier, which is the honest description of a mouse-tagged paper. The chemical is still matched on its MeSH id alone, never the word (invariant 7).

**PubTator autocomplete is not species-aware and must not be used to resolve a gene.** Asked for `XDH` it returns `NCBIGene:708046`, a non-human ortholog, and human XDH (7498) is not in the first eight hits; `ADSS2` returns 550502 rather than 159. HGNC is human by definition and is now the only gene resolver in this path (invariant 3).

**A typed relation query is a query type, not the literature.** `relations:ANY|@CHEMICAL_Metformin|@GENE_ADSS2` returns **1** record; free text on the gene's approved name, "metformin adenylosuccinate synthase", returns **30**. Across all four pairs the relation index supplied 0, 0, 1 and 1 records while free text supplied 10, 11, 11 and 10. The probe now runs both and reports them separately. This is `D-041`'s rule applied to a second endpoint: before concluding a source lacks something, check which endpoint you asked.

### Not measured

**The probe's model half has never run.** The anchors need no model call — their candidate set is empty before the model is reached — so the conclusion above costs nothing and depends on no credential. But the route from a selected sentence to a `VerifiedReading` is exercised only by `extract score`, not by this command; the control's 6 sentences would cost about 6 cents to read and are the obvious first test.

**"No paper reports it" is a claim about PubTator, not about the literature.** Two endpoints and every section agree, and PubTator indexes PubMed with PMC full text where available. It is not a systematic review: a paper PubTator has not annotated, or one whose relevant sentence names neither entity in a way the tagger caught, is invisible here. The honest statement is that **PubTator carries no such sentence**, which is also precisely the corpus Engine L can ever see.

**Whether a different compound or paralog would do better is untested.** This probed three pairs plus a control. `OQ-13`'s value for unseen cases is not measured by it, and the generated set's 449 eligible candidates were not probed.

**Nothing changed in any pipeline metric.** No wiring, no Slot 2 fill, no emission. Slot 3 still blocks all 449 eligible candidates (`D-044`).

### What this decides

**Do not wire extraction to Slot 2 in order to recover the anchors.** It cannot: the sentences are not there. The blinded `--no-curated` arm stays at recall @1 0.0% through the literature route, and that figure is now explained rather than outstanding.

**`OQ-5` is unaffected and `OQ-13` is narrowed.** Extraction remains the right instrument for cases where the number exists — `D-045` measured 0 false positives on 22 wrong rows and 92.9% true readings — but the anchors are not such cases. Their Slot 2 came from a screen and a hand-read, which is what `D-044` said when it withheld them, and this is the measurement behind that sentence.

## D-045 — `OQ-13`'s extraction half: the model names the roles, code checks the quote
**2026-11-03 · measured 2026-11-04 · Status: active**

`D-041` put deterministic extraction at **18/40 (45%)** over hand-read full text and sorted the 22 failures into five classes. Every one is a question about a sentence's experimental structure rather than about words near a number:

| class | n | the question it asks |
|---|---|---|
| `agent_measurand_swap` | 5 | which noun was administered, and which read out |
| `another_agent_owns_the_number` | 5 | whose number is it, when two agents appear |
| `not_an_effect_size` | 5 | is this a change, or a residual level or a dose |
| `measurand_is_not_a_gene_product` | 5 | is the thing measured this gene's product |
| `agent_is_a_control_or_not_a_compound` | 2 | is the agent a compound at all |

The distribution is nearly flat, so there is no dominant bug to patch. That is the argument for the model-extracts-and-cites route invariant 5 permits, and this is that route.

### What was built

**`dr_sources::anthropic`** — the model half. One passage and one tagger-proposed `(chemical, gene)` pair in; a `RawProposal` out, constrained by a JSON schema. `claude-opus-5-5`, effort `high` (its default is `medium`), adaptive thinking, `anthropic-version: 2026-10-21`. Cached under `(anthropic-extraction, <the whole request body>, date)`, so a prompt, model or effort change misses the cache by construction and a re-score costs nothing.

**The schema makes the model name the roles before it gives a number.** `agent`, `agent_is_a_compound`, `measured_entity`, `measured_entity_is_the_gene_product`, `magnitude_kind` and `measurand` are all required. That is the design decision: asking for a magnitude and a measurand and trusting them reproduces the deterministic route's failure mode with a larger bill. `MagnitudeKind::ResidualLevel` exists **to be returned and then rejected** — "restored to 83% of control" is a reading worth recording, and not an effect size.

**`dr_layer2::extract::verify`** — the deterministic half. Nothing the model returns reaches a score without it, and it contains no judgement about biology.

**The honesty split is explicit.** `Rejection::checked_against_the_article()` is true for exactly two of the ten rejection states — the quote is in the retrieved text, and its section can report this paper's own result. The other eight reject the model's own structured answer. They are judgements, recorded in fields a reader can audit rather than folded into a verdict, and a precision figure must say how much of it rests on the model. `D-042`'s lesson applied before the defect rather than after it.

**A verified reading is not a `MeasuredEffect` and cannot fill Slot 2.** `VerifiedReading` is its own type because three things are still missing and none is extraction's to supply: a `CompoundRef` with an approved status (invariant 7), a `GeneRef` accession (invariant 3), and `Levels` (`D-044`). `D-033` is the warning — a value that *looked* like an effect size was passed into the parameter named for one, and every candidate downstream reported the same fabricated number.

**`dr_bench::extract_gold`** — the ruler. Offline and deterministic: outcomes are produced first and scored second. `score_row` has a state the obvious design omits — `DisagreedOnMagnitude`, for a row the model proposes with a number the hand-read does not carry. It is **never counted as correct and always counted against precision**, because the model may be reading a second number in the same passage and the scorer must not decide that. Excluding it would let a route improve its score by being unintelligible.

### Measured

**The retrieval half covers the whole target: 40 of 40 gold rows have full text and a locatable quote** (`dr extract score --dry-run`, no credential needed). So the model route's denominator is the full 40 and its precision is directly comparable to the 45% baseline, with no coverage caveat. This also exercises `locate_verbatim` against 40 hand-typed quotes in live cached text — whitespace normalisation holds on all of them.

**`dr_bench::extract_gold` reproduces the published baseline from the file**: 40 rows, 18 usable, 10 stating a Slot-2-eligible measurand, 8 of those usable — 45.0% and 80.0%. A scorecard that cannot reproduce the baseline it prints is measuring something else.

**The route ran on 2026-11-04, all 40 rows, `claude-opus-5-5` at effort `high`, for $0.61** (85,875 input + 13,206 output tokens). Thinking was adaptive and spent 0 to 454 tokens per row, 3,417 in total — nothing on the easy rows and real effort on the ambiguous ones.

| | deterministic | model route |
|---|---|---|
| proposed | 40 | 14 |
| false positives on the 22 wrong rows | 22 | **0** |
| precision, strict | 45.0% | 64.3% |
| precision, as a true reading of the article | — | **92.9%** |
| measurand right, where checkable | 6 of 10 (60%) | **5 of 5 (100%)** |

**Zero false positives is the result, not precision.** The deterministic route proposes all 22 wrong rows; the model declined all 22, each citing the rule that decides it, and `D-041`'s five error classes — nearly flat at ~5 apiece — are each now zero. For a project whose failure mode is a confident wrong candidate rather than a missed one, this matters more than any precision figure.

**The strict and article-true figures differ by four rows, and reading them is what settled the measurement.** Each of the five magnitude disagreements was checked against the cached full text, both quotes verbatim in the article:

| row | verdict | what separates the two numbers |
|---|---|---|
| 20 | both true | 2.5x in C2C12 cells (Fig 1a), 1.4x in *mdx* primary myoblasts (Fig 1b), same 1 nM dose |
| 21 | **gold right, route wrong** | ~2x is Fig S1b at n=3, superseded by the n=12 replication quoted in Fig 3a — one experiment, not two conditions |
| 24 | both true | 2.6x in RL-14 cells, 2x in H9c2 cells, two near-identical sentences |
| 26 | both true | 32.0% is total NKCC1, 28.3% is phospho-NKCC1, one sentence |
| 36 | both true | 22.9x at 0.5 mM, 37.3x at 0.75 mM, same PBT24 cells |

**The ruler was wrong in three ways and the run found all three.** `D-041` named measurand as the axis along which one triple reports several magnitudes. There is a second axis — **experimental condition**: dose, cell system, figure panel, total versus phosphorylated protein — and nothing in the extraction contract or the gold set carried it, so a true reading of a different condition scored as an extraction error. Four of the five disagreements were that. The gold set now records a `condition` per reading and hand-verified `alternates`, and `RowScore::AgreedOnAnAlternate` is a third outcome that is never folded into agreement. Second, the file recorded the deterministic route's **wrong** measurand on its two `measurand_label_wrong` rows and the correct one nowhere but prose, so the ruler reported "no checkable label" on exactly the two rows where the question was live — while the route had corrected both. `correct_measurand` fixes that. Third, the 80% figure is defined over the quadruple and excludes the measurand, so two of its eight numerator rows carry a wrong label.

**The bar is 60%, not 80%** (correcting this record's own earlier claim and `CLAUDE.md`'s). `verdict: usable` is the quadruple (agent, gene, magnitude, direction) and says nothing about whether the stated measurand was right. Requiring both — which Slot 2 does, since `Measurand` is a required argument (`D-043`) and `D-041` found 62 pairs differing *only* by measurand — the deterministic route is right on **6 of 10, 60%**. 80% answers whether the quadruple is right; 60% is the Slot 2 bar; both are now printed and pinned apart.

**A fully cached re-score needs no credential.** `anthropic::extract` takes `Option<&str>` and serves a cached reading before asking for a key, for the same reason `--dry-run` does: a reading already on disk is the answer, and changing the scorer must not cost money. The re-score that produced the figures above ran at zero cost.

### Not measured

**The route has not been run twice.** One run, one cache date, no re-ask with a different prompt. Nothing here establishes variance between runs, and a single measurement of a non-deterministic reader is a point estimate quoted as if it were a rate.

**Row 21 is the only unexplained error and n=1 says nothing about its class.** Picking a preliminary value over its own replication is a plausible failure mode to find more of; one instance is not evidence of one.

**Four usable rows were declined and the declines look right, but they were not adjudicated** (rows 11, 15, 22, 30). All four carry `measurand: unspecified`, so none could fill Slot 2 even if extracted perfectly (`D-043`), and the route's stated reasons are structural — a PK paper citing an in-vitro benchmark from earlier work, a cofactor potentiation, serum Ang 1-8 in pg/mL, a kidney peptide level. Three of those are measurands that are not gene products. **Recall 50% is therefore over a denominator that includes 10 usable rows the pipeline cannot use**; over the 8 usable rows that state a Slot-2-eligible measurand the route attempted 8 of 8. The honest reading is that this gold set's `usable` label and Slot 2's requirements are different questions, which its own header has said since `D-041` and no figure in it reflected.

**Closing `OQ-13` alone moves generated-set emissions from 0 to 0.** Slot 3 is unfilled on 449 of 449 eligible candidates regardless (`D-044`). The measurable win is on the blinded anchor arm, where `--no-curated` scores recall @1 0.0%.

**Whether the anchors are recoverable from literature at all is unknown.** The blinded arm withholds two hand-read measurements; nothing establishes that a paper reports allopurinol on CDKL2 with a magnitude. If none does, the blinded arm stays at 0.0% however good extraction gets — which is itself a result worth having, because it would say the anchors were never literature-derivable.

**Decided 2026-11-03.**

**Reverses if:** the measured run comes in below 45%, in which case the route is worse than the regex it replaces and the finding is that this task is harder than its error classes suggest. A run between 45% and 80% keeps the route unwired and reopens the question. The scaffolding — the gold scorer, the dry run, the verification gate — stands either way, because it is what makes any future answer checkable.

---

## D-044 — A ratio is not a quantity, and a measurand is not a readout

**Built 2026-10-31**, from a reading of *"Stage 4 — blinded run packet"* (a team document dated 2026-10-31, `~/Downloads`) against this codebase.

### What the packet is, and what it is not

A stage-by-stage execution spec for one case: §0 supplies the CDKL5 anchor patient, §2–§6 specify Stage 3 and Stages 4a–4d, each emitting named fields before the next begins. It is written in the v0.1 *Stage* vocabulary (`ARCHITECTURE.md` §1), not this repo's Layer 1/2/3, and its imperative address — *"do not fill a field you cannot source"*, *"fixed; do not re-decide these"* — is prompt-shaped: those are guardrails against something that improvises, not against a compiled binary.

It is **not a test set.** It carries no labels, no answer key and no metric, so nothing can be scored against it the way `bench/labeled_set.yaml` is scored. What makes it *blind* is that it never names CDKL2 or allopurinol: it withholds the answer, not the input. Its value is as a field-completeness spec — run it, and the fields we cannot source are the work list.

Five changes follow from that reading. Three of them close gaps the packet is right about; one is a label the packet is right to insist on and wrong to let us gate on yet; one was a defect in our own input contract that the packet exposed by carrying more of the case than we do.

### 1. The anchors' answers are compiled into the binary

`ScreenLibrary::builtin()` carries the Rarebase allopurinol → CDKL2 measurement with its accession; `CURATED_LITERATURE_MEASUREMENTS` carries the two ADSS2 papers. Both are legitimate evidence — a human read those sources, the readings carry provenance — and both make the anchors useless as a test of the *method*, because the result the run is asked to find is one of its inputs. There was no way to turn either off.

`CuratedEvidence::{Admitted, Withheld}` is now a field of `Layer2Config` and the global `--no-curated` flag, resolved once next to `--structures` and `--redundancy` and for `D-028`'s reason: a run mode that reaches some commands and not others reports different answers for the same case without saying so. Under `Withheld` the screen library is **empty, not reduced** — the only built-in entry is the answer — and the curated literature lookup is skipped.

This does not make our existing numbers wrong. It makes it possible to say which kind of run produced one, which could not be said before. **`recall @1 50.0%` on the anchors has always been a measurement of a pipeline that was handed one of its two answers**; that sentence was true yesterday and unwritable.

### 2. The seven dimensions measure resemblance; none measures quantity

Dimension 4 looks closest and is not it: `score_expression_overlap` scores the paralog's own expression against a curve saturating at 31 TPM, combined with the pan-tissue log-TPM cosine against the disease gene's *shape*. Neither is a ratio. A paralog can score well on all seven and be present in amounts too small to compensate.

`ParalogAbundance` is that ratio, computed from the GTEx records dimension 4 already holds — numerator and denominator from one dataset, one tissue, one unit, because a ratio across sources describes neither of them. **Measured for the CDKL5 anchor** (GTEx v8 medians, `.dr-cache/gtex/2026-10-24`):

```
Brain_Cortex              CDKL2 3.579 / CDKL5  8.111 = 0.441
Brain_Frontal_Cortex_BA9  CDKL2 4.513 / CDKL5 11.895 = 0.379
Brain_Hippocampus         CDKL2 1.733 / CDKL5  3.470 = 0.499
```

So CDKL2 sits at roughly **0.38–0.50× CDKL5** across the case's own target tissues. Perfect resemblance still leaves a quantity question the composite never asked.

**Reported, never weighted.** It is deliberately not a `DimensionStatus` and cannot reach `composite_score`. An eighth weighted dimension walks straight into `OQ-12`: the denominator excludes unscored dimensions, so a candidate measured low scores worse than one never measured, and this measurement exists for some pairs and not others. (**`OQ-12` resolved 2026-11-05 in `D-047`**, so this objection no longer holds. The remaining one is the weight vector: `WEIGHTS` sums to 1.0 and every figure in this record is a share of that scale, so admitting an eighth entry means re-deriving all eight weights and re-reading the records that quote them.) The packet hits the same wall and says so — *"a missing measurement is not a low value"* — and does not solve it either. `NotMeasured` is an enum state, not `0.0`, for exactly that reason.

The tissue reported is the one where the **disease gene** is highest, because that is where the deficit is largest; taking the maximum ratio would pick the tissue that flatters the paralog. `per_tissue` carries the rest, so the choice is auditable rather than merely stated.

### 3. A fold change alone is uninterpretable

`log2_fold_change` says how much the gene moved and never how much there was. A paralog at 0.001 tripled to 0.003 is a strong relative effect and a negligible absolute one, and nothing in `MeasuredEffect` could tell those two records apart.

`Levels::{Known{baseline, reference, units, source, context_match}, NotAvailable}` is now a **required argument** of `MeasuredEffect::new`, for `D-043`'s reason: a field that can be silently absent is a field that will be silently wrong. `NotAvailable` is constructible and honest — most published fold changes do not report what they were a fold of — and what is impossible is forgetting to say. `ScreenEntry` gained the same field with no serde default.

**The anchor now carries the arithmetic**, and carrying it is what exposes the problem with it:

```
baseline 3.579 TPM x 2.53 = 9.054 TPM, against reference 8.111  ->  1.116x of reference
```

Near parity — and `context_match: Transferred`, which is the point. The 2.53× was measured in iPSC-derived NGN2 neurons; the levels are GTEx adult post-mortem bulk cortex. The arithmetic runs either way. What the type adds is that the transfer is now a stated property of the record instead of an assumption each reader has to reconstruct. **That number must not be quoted as a context-matched result**, and a test asserts the `Transferred` tag so it cannot quietly become one.

### 4. A measurand is not a readout — and this one labels, it does not block

The sharpest claim in the packet, and it lands on our flagship result. CDKL5 is a kinase. "Working" means its substrates get phosphorylated. **No transcript measurement shows that, however large** — and the entire CDKL5 anchor Slot 2 is a transcript measurement.

`GeneClass` (7 states, from UniProt keywords via a new `fetch_gene_class`, carrying the keyword that decided it) and `EvidenceCeiling::{Functional, ExpressionProxy, Undetermined}`, joined by `Measurand::ceiling_for(class)`. Abundance is a proxy for **every** class, because how much product exists is not what any of these classes' functional readout asks; `Activity` is functional; an unresolved class or measurand is `Undetermined` and never quietly `Functional`.

**It is reported and does not gate, and that is a deliberate incompleteness.** Gating would withdraw both anchors on the strength of a keyword rule, and what gating costs has not been measured — which is the `D-038` pattern: measure the cost of the fix before applying it. A test pins that a proxy ceiling still fills Slot 2 and still builds a candidate, so the restraint is structural rather than an omission someone later reads as a bug.

`TranscriptReach` is a separate answer from the ceiling and is the planning one: for a kinase **no amount of better literature extraction produces a functional Slot 2 fill**, so such a target is `OQ-14`'s problem and not `OQ-13`'s. That is a sharper statement of the `OQ-13`/`OQ-14` split than `D-040` could make, and it is per-target rather than per-population.

### 5. The case file was discarding the case

The packet's §0 states the anchor patient in more detail than `cases/cdkl5_n1.yaml` did: nine HPO accessions against three, an age at onset, and seven failed antiepileptics. Three of the six added terms — constipation, sleep disturbance, drooling — are quality-of-life targets this project explicitly treats as in scope (`CLAUDE.md`: *"fewer seizures, better motor or GI function"*), and with no term for them **the pipeline could not propose a GI or sleep candidate for this patient however good the evidence was**.

This is the eleventh instance of the recurring class, one step further upstream than `D-042`: not information the code failed to read, but information the input contract never admitted. `CaseInput` gained `age_at_onset` and `prior_treatments`, both documented as carried-not-yet-read.

Checking it found a live Slot 4 blind spot. **`HP:0011097` (epileptic spasms) was not in `PhenotypeFamily`'s seizure table.** A case specified with the clinically specific term rather than the generic `HP:0001250` derived **no seizure family at all**, so the Slot 4 hazard scan would have run with an empty keyword list and failed closed on a label it never read — `D-020`'s defect, reached by a different route. Added. The anchor case now exercises that path, because its seizure term is the specific one.

`prior_treatments` holds names, not accessions, and deliberately: only cannabidiol and phenobarbital resolve to a single-ingredient label in the OpenFDA cache, and inventing RxCUIs for the other five is the fabrication `CLAUDE.md` forbids. Invariant 3 applies the moment anything reads the field.

### What did not move, and why that is the expected result

**Anchors, curated admitted: byte-identical to the pre-change run.** Allopurinol `EMITTED #1`, metformin the one unlabeled emission, `recall @1 50.0% | @5 50.0% | @10 50.0% | MRR 0.500`, abstention 0%, 0 differentiating pairs. Predicted before running, for a reason that holds generally: the ceiling labels and does not gate, levels are additive, and abundance is reported outside the composite, so none of the three can move a ranking.

### The measurement that does move, and it is the point of the change

**Anchors, curated withheld (`--no-curated`), same cache, only the flag differing:**

| | admitted | withheld |
|---|---|---|
| recall @1 / @5 / @10 | 50.0% | **0.0%** |
| MRR | 0.500 | **0.000** |
| abstention | 0 of 2 | **2 of 2 (100%)** |
| emissions | 2 | **0** |
| allopurinol | `EMITTED #1` | `NOT SURFACED` |

Both anchors abstain at `AllWithheld`. The eligible-population tally says exactly where:

```
BM-001 ADSS1   6 eligible of 13 considered   slot1 3/0  slot2 6/0  slot3 6/0  slot4 0/3
BM-002 CDKL5   9 eligible of 26 considered   slot1 3/0  slot2 9/0  slot3 9/0  slot4 0/4
```

**Slot 2 is unfilled on 15 of 15 eligible candidates.** Slot 1 fills. Slot 4 evaluates and fails some. The entire anchor result — the only non-zero recall figure this project has ever produced — rests on two hand-read measurements that were compiled into the binary.

That was knowable before today and it was not measurable, and the difference matters: "the pipeline recovers allopurinol" and "the pipeline was handed allopurinol and reported it" were written the same way. **`recall @1 50.0%` is now a number with a named arm**, and the blinded arm of the same benchmark is 0.0%.

Note what one curated row was doing: the Rarebase entry carries `tissues: vec![Tissue::Brain]`, so it fills **Slot 2 and Slot 3 together**. Withheld, the remaining CDKL2 candidates are SigCom LINCS hits in cancer lines, which have neither. The anchors were never different in kind from the generated set's 449 — only in that a person had read the papers.

### What gating on the ceiling would cost, measured rather than guessed

The reason `EvidenceCeiling` labels instead of blocking:

| population | Slot 2 fills | would become `ExpressionProxy` | cost of gating |
|---|---|---|---|
| anchors, admitted | 2 | 2 | **2 of 2 emissions (100%)** |
| anchors, withheld | 0 | 0 | 0 |
| generated set | 0 of 449 eligible | 0 | 0 |

Allopurinol → CDKL2 is `Transcript` on a kinase; metformin → ADSS2 is `TranscriptAndProtein` on a metabolic enzyme. **Gating on the ceiling today removes every emission this project has ever produced and changes nothing anywhere else.** That is not an argument that the ceiling is wrong — it is the reason the decision needs a measurement it does not yet have, and the reason this record ships the label and stops.

### A finding from feature 7 that was not in the packet

Running the abundance ratio over all nine CDKL5 paralogs, the composite ranking and the quantity ranking are close to inverted at the top:

```
#1 CDKL2  composite 0.653   0.379x    #4 CDKL3  composite 0.464   0.253x
#2 CDKL1  composite 0.606   0.138x    #5 CDK17  composite 0.428   2.076x
#3 CDK5   composite 0.486   6.996x    #6 CDK20  composite 0.424   1.977x
```

(GTEx v8 medians in `Brain_Frontal_Cortex_BA9`, the target tissue where CDKL5 is highest.)

The two paralogs that rank first and second on resemblance are present at **0.38x and 0.14x** of the disease gene. The one present at **7x** ranks third. This does **not** say CDK5 is the better target — it has different substrate specificity, which is dimension 3's job and where it scores lower — and it does not say CDKL2 is wrong, since allopurinol's 2.53x carries it to roughly parity. It says the composite was never measuring quantity, that the quantity is available and was being discarded, and that a reader comparing candidates now has the number in front of them. Weighting it is `OQ-12`'s problem and is not done here.

### What is deliberately incomplete

- **The ceiling does not gate**, per the measurement above.
- **`age_at_onset` and `prior_treatments` are carried and not read.** Nothing resolves a developmental window; nothing checks a candidate against a failed treatment. Both are in the file so a later stage can read them, which is the whole lesson of the eleven instances.
- **`AbundancePrecision::CellType` is unconstructed.** Nothing resolves a cell type, so every ratio is `Coarse`. The variant exists so that a later resolved-context ratio is a different value rather than the same number with a better reputation.
- **Levels are supplied by hand for the one anchor that has them.** The type makes the field impossible to omit; it does not make levels obtainable automatically, and `NotAvailable` is what every other effect carries. This is `D-043`'s limit restated, and it has the same answer: the type is the prerequisite, not the solution.
- **Stage 4a is not built.** No cell type, no developmental window, no coverage score. The packet's 0.3 coverage threshold is a scalar cutoff on a four-component score with no derivation given, listed under "fixed; do not re-decide these" — which is `OQ-12`'s shape exactly. The four components and the `profile_match` categories are worth taking; the scalar wants a source first.

### Reverses if

- Someone measures what gating on `ExpressionProxy` costs once Slot 2 can be filled without hand-reading, and the answer is small. Then the ceiling should gate, and `EvidenceCeiling::ExpressionProxy` becomes a `SlotFailure` under `D-037`'s contract rather than a label.
- ~~`OQ-12` is resolved in a way that makes an eighth dimension safe.~~ **Done, 2026-11-05 (`D-047`):** an unmeasured dimension now widens a candidate's interval rather than flattering its mean, so coverage that differs between pairs is no longer a reason to keep the measurement out. `ParalogAbundance` can move into `ParalogDimensions` — once someone derives eight weights that sum to 1.0 and re-reads every record quoting the current seven.
- The coworker's packet turns out to have an output half with an answer key, in which case parts of this record are answering the wrong question and the conformance exercise should be redone against theirs.

---

## D-043 — A magnitude is not an effect size until it says what it measured

**Built 2026-10-30**, the first half of `OQ-13`'s extraction work. `D-041` named this and deliberately did not build it; the type now exists and the Slot 2 gate reads it.

### The finding this encodes

`D-041` measured it. PMID 22028826 reports nabumetone's effect on utrophin three times and all three are right:

| magnitude | measurand |
|---|---|
| **1.8-fold** | mRNA |
| **1.2-fold** | protein |
| **3.5-fold** | promoter reporter |

Across the full-text corpus, **152 of 869** distinct (pmid, chemical, gene) pairs carry more than one magnitude and **62 differ only by measurand**. So a Slot 2 fill without one is not *approximately* right — it is ambiguous across numbers that disagree by threefold, and a report quoting one is making a claim the paper does not support. This is `D-033`'s class with a different substitution: a number sitting near the right words is not the quantity the slot asked for.

It also cannot be recovered later by heuristic. `D-041` tried: a keyword rule labelled the 1.2-fold *protein* result "mRNA" because the word appears in the trailing clause.

### What was built

`dr_core::evidence::Measurand`, seven states, and `MeasuredEffect::new` takes it as a required argument rather than an `Option`.

| state | fills Slot 2 | is abundance |
|---|---|---|
| `Transcript` | yes | yes |
| `Protein` | yes | yes |
| `TranscriptAndProtein` | yes | yes |
| `Activity` | yes | **no** |
| `PromoterReporter` | **no** | no |
| `NotAGeneProduct(String)` | **cannot be built** | no |
| `Unspecified` | **no** | no |

Four choices in that table are load-bearing:

- **`Activity` fills Slot 2.** Slot 2 asks by how much the compound changed the target, and inhibiting an enzyme is how most approved drugs act on one — allopurinol on xanthine dehydrogenase is the project's own example. It is flagged as the state where the *sign* is easiest to invert: an n-fold increase in **inhibition** is a decrease in activity, whatever verb the sentence uses, which is how gold row 9 reads "enhances" over a falling quantity.
- **`PromoterReporter` does not.** It measures a construct's promoter, not how much product is present. It is also the largest of nabumetone's three numbers and so the one a ranker would most like to quote.
- **`NotAGeneProduct` is a construction error, not a weak result.** A muscle mass, a current amplitude or a cell count is not a compound's effect on a gene, so `MeasuredEffect` is the wrong home for it and `EffectError::MeasurandIsNotAGeneProduct` names what was measured instead. This is the largest error class in the hand-read gold set: 5 of 40 rows. It carries a `String` because that is a rejected label for the trace and never an identity — the same shape as `Section::Unknown`, and not a violation of invariant 3.
- **`Unspecified` is constructible and does not fill.** It is an honest reading of 30 of the 40 gold rows and must stay recordable; what it must not do is satisfy invariant 1. Same shape as `EffectEvidence::DirectionOnly` after `D-033`.

**Slot 2 is now the second slot that can be filled and fail.** `SlotFailure::MeasurandCannotAnswerSlot2` and `BuildError::MeasurandCannotAnswerSlot2 { measurand }`, following `D-037`'s contract exactly: the number was retrieved, it is in hand, and reporting that as "no effect size found" would send the next session after a paper we already have. The per-slot tally needed no change — it counts `unfilled` and `failed` per slot generically, which is `D-037`'s design paying off rather than being re-litigated.

### Measured against the gold set

The cost and the benefit are both real and both numbers are now pinned by a test:

| | rows | usable | precision |
|---|---|---|---|
| everything the deterministic route proposes | 40 | 18 | **45.0%** |
| rows where it states a Slot-2-eligible measurand | **10** | **8** | **80.0%** |

So the requirement trades volume for precision: a quarter of the proposals at nearly double the hit rate. **10 usable readings are blocked**, and they are blocked because the extractor never said what it measured, not because the reading was wrong. That is the right direction for a gate whose output a clinician may act on — invariant 1 blocks an empty slot rather than discounting a score — and 80% is the figure a model extraction route now has to beat, not 45%.

The gold set's own vocabulary (`mrna`, `protein`, `activity`, `unspecified`) is asserted to be a subset of the type's, so the ground truth and the pipeline cannot drift into measuring different things — `D-038`'s habit of checking a declaration against what the source actually sends.

### Measured against both benchmarks

**Anchors byte-identical.** Allopurinol EMITTED #1, metformin the one unlabeled emission, 0% abstention, recall @1 50.0%, MRR 0.500. Predicted before running, and the reason is worth recording: allopurinol's Slot 2 comes from the Rarebase NGN2 screen, which is RNA-seq (`D-010`'s `DirectCellScreenAccession` note), so it is `Transcript`; metformin's comes from Cheng 2022, which measures ADSS2 by qPCR **and** western blot and reports ~1.8-fold for both, so it is `TranscriptAndProtein`. Neither anchor ever rested on an unstated measurand, because a human read both papers.

That is also the honest limit of this result: **the two measurands in the production tables were supplied by hand-reading, exactly as the magnitudes were.** This change makes the field impossible to omit; it does not make it possible to obtain automatically. That is the extraction half of `OQ-13`, still open and still blocked here for want of API access.

**Generated set: no change expected and none found.** Slot 2 was already unfilled on 449 of 449 eligible candidates (`D-037`), because `D-033` left Engine S unable to fill it from a rank statistic and Engine L fills it only from the two curated ADSS2 rows, neither of which is in this set. A type that gates a fill cannot change a population where nothing was filling.

### Why it is a required argument and not a defaulted field

A `serde` default or an `Option` would have made the 30 unlabelled gold rows compile into Slot 2 fills, which is the defect. `ScreenEntry` and `CuratedPaperMeasurement` both gained the field with no default, so a screen library loaded from YAML must state it. This is the `D-038` lesson at the type level: a field that can be silently absent is a field that will be silently wrong.

**Reverses if:** a route appears that obtains the measurand reliably without a measurand-aware extractor, which would make the requirement free rather than a trade. Nothing in `D-041`'s measurements suggests one.

---

## D-042 — A withheld report must name the flag that blocked it

**Found 2026-10-30** while running the anchor benchmark to check `D-041` for regressions. Nothing had regressed. This was already there, introduced by `D-039` the same day.

### What the report said

```
x Clozapine -> CDKL5 | Engine K (TxGNN rank #1) | slot4=failed
    why: ... AND direction check FAILED: OpenFDA warnings_and_cautions on
    CLOZAPINE names "seizure", which CLOZAPINE is indicated for; treated as
    the clinical setting, not a hazard (OQ-20)
```

It reports the failure and then explains it with the one match that was explicitly held **not** to be a hazard. The `boxed_warning` that actually failed it is not mentioned. A reader auditing the abstention would conclude Slot 4 passed.

**The gate was right the whole time.** `dr layer3 direction Clozapine` listed both the discounted match and the boxed-warning hazard, risk `High`, `direction_check_passed=false`, and emission was correctly blocked. Only the one-line summary in the run report was wrong. Tenth instance of this project's recurring class, and the third in the *reporting* layer specifically after `D-035` and `D-037` — a correct check garbled on the way to the reader.

### Why it appeared when it did

`SafetyVerdict.flags` was `Vec<String>`: one flat list, no way to ask which entry blocked. Two sites in `crates/layer3/src/lib.rs` quoted `flags.first()` as the failure reason — the Engine L/S/P arm and the Engine K arm. That worked by luck while every flag in the list was a hazard.

`D-039` then put **discounted** matches into the same list (`OQ-20`: a label naming the phenotype it treats, so dantrolene is not vetoed for mentioning malignant hyperthermia). Discounted matches are deliberately *reported, never dropped* — which is right, and which made the first element of the list no longer the blocking one. Clozapine is the case that shows it because it carries both at once: one discounted `warnings_and_cautions` match and one `boxed_warning` hazard, with the discounted one first.

So `D-039` was correct and incomplete: it fixed what the gate decides and left the report reading the decision off a list position.

### The fix, and what it is not

Not a sort order, and not a keyword scan of the flag text. `D-039`'s own lesson is **"do not reach for another keyword rule when a hazard looks wrong; ask which section said it"** — so the answer travels in the type.

`SafetyFlagKind` has five states, each already a decision the pass was making:

| kind | blocks | source |
|---|---|---|
| `BlockingHazard` | yes | label hazard match, OnSIDES extraction, PubTator `CAUSE` edge |
| `CheckNotPerformed` | yes | no hazard vocabulary derived (`D-020`) or no SPL label retrieved (`D-034`) |
| `DiscountedClinicalSetting` | no | the label's own indication accounts for the match (`D-039`) |
| `TargetCeiling` | no | Layer 1c target ceiling carried forward |
| `Informational` | no | a boxed warning that is not about this phenotype (metformin's lactic acidosis) |

`blocks()` is exactly the two states that set `direction_check_passed = false`, and `SafetyVerdict::failure_reason()` is built from those. Two further choices matter:

- **A passing check returns `None`.** There is no failure to explain, and asking for one is the caller's bug rather than an invitation to quote something.
- **A failed check with no blocking flag returns "the reason is missing, not absent".** That state is a defect in the pass itself, and `D-035`'s habit applies: a report must never invent a reason it cannot source. `flags_and_verdict_agree()` asserts it cannot happen, checked over every verdict shape the slot produces.

Renderers now print the kind, blocking flags first (`! [hazard]` / `- [clinical setting, discounted]`), and the CSV carries it so the distinction survives into anything downstream.

### Measured

**No metric moved, on either set.** Anchors byte-identical before and after — recall @1 50.0%, MRR 0.500, allopurinol emitted #1, ganaxolone not surfaced, metformin as the one unlabeled emission. Emission decisions never depended on the summary text. What changed is that the summary is now true.

**Measured over the generated set 2026-10-31**, diffing the full live run against `data/benchmark/runs/generated_set_2026-10-30_post_D-039.json`: of the 5 withheld labeled pairs carrying a rationale, **3 named a non-blocking `TargetCeiling` flag** as the reason Slot 4 failed — desflurane and sevoflurane on BM-M007 and haloperidol on BM-M032 each explained a malignant-hyperthermia or Parkinson's `contraindications` failure with a PubTator oncogenic relation on an unrelated target. All 3 now name the contraindication; isoflurane gained its second matching section; dantrolene is unchanged. **0 of 5 now cite a non-blocking flag.** Clozapine showed the defect's shape; this is its frequency, and it is not rare.

The snapshot diff was purely structural: every message byte-identical, each flag gaining its kind, no verdict altered. It gained a **dantrolene** case, because the snapshot had no discounted flag at all and therefore could not have caught this — a flag present, `discounted_clinical_setting`, `direction_check_passed: true` is the exact shape that broke the report.

347 tests pass (6 new in `crates/layer3/tests/a_report_names_the_flag_that_blocked.rs`), clippy and fmt clean. `*.snap.new` is now gitignored; a stray pending snapshot in the tree reads as an unreviewed diff.

**Decided 2026-10-30.**

**Reverses if:** nothing foreseeable. The `Vec<String>` form cannot express the distinction the report needs, so going back would reintroduce the defect by construction.

---

## D-041 — `OQ-13`'s first blocker was retrieval, not extraction: we had never fetched the text

**Measured 2026-10-30.** Asked to start `OQ-13`. `D-040`, written hours earlier, concluded that deterministic effect-size extraction gets the gene right and the agent wrong — "roughly 2 of 10 usable" over "21,086 cached PubTator documents" — and recommended a model that extracts and cites. The recommendation stands. **The measurement behind it was taken over the wrong text, and the funnel it reported has two population errors in its first line.**

### What the corpus actually was

`crates/sources/src/pubtator.rs` speaks `/search/`, and a search hit carries `text_hl`: **one query-matched highlight sentence**. Measured on the live cache:

| | |
|---|---|
| cached result records | 21,086 |
| **distinct PMIDs among them** | **4,134** |
| records carrying an `abstract` | **0** |
| distinct PMIDs with a PMCID | **666 (16.1%)** |

So `D-040`'s denominator counted the same paper up to five times, and its numerator was not documents but single sentences — each chosen by the search engine for matching the *query*, not for containing a number. "126 of 21,086 sentences carry a quantitative statement (0.6%)" is not a fact about biomedical prose; it is a fact about relevance highlighting. That is `D-019`'s population error for the fifth time, and this time I made it while writing the record that warns about it.

**And the field that would have shown this was in every response and in none of our structs.** `SearchHit` never declared `pmcid`. It is the one field that says whether full text — and therefore any magnitude at all — is reachable for a paper. This is `D-038` with the sign reversed: there the struct named a key the API never sends, here the API sent a key the struct never named. Ninth instance of the class.

### What the text contains

`publications/export/biocjson?pmids=…&full=true` returns the whole annotated article. (`pmcids=` is not a parameter; the API answers `["pmids is a mandatory parameter."]` with a 400. Address a PMC article by its PMID.) All 666 fetched, 0 failures, 178 MB.

| | snippet route | full-text route |
|---|---|---|
| papers | 4,134 | 666 |
| sentences | 4,134 | **213,096** |
| sentences with a magnitude | 126 | **8,028** |
| candidate effect statements | 60 | **407** |

**The text was never the limit; the retrieval was.** 6.8× the candidates from 16% of the corpus.

The known-answer case shows why in one paper. PMID 22028826's **abstract** says nabumetone "is able to upregulate endogenous utrophin mRNA and protein" — a direction, no number, so `EffectEvidence::DirectionOnly`, which by design does not fill Slot 2. Its **body** reports **1.8-fold (mRNA)**, **1.2-fold (protein)** and **3.5-fold (promoter)** for the same compound and the same gene, and its **discussion** reports a 2-fold figure that belongs to earlier work and is a therapeutic threshold. An extractor reading abstracts finds nothing; one reading the body finds three different right answers; one ignoring sections reports a borrowed number as a result.

That is now structural. `Section` is a category with `reports_a_measured_result()`, and an unknown section type answers `false` — `METHODS` alone holds 4,307 of the 8,028 magnitudes and not one of them is an effect.

### The measured precision, and a gold set so the next claim is checkable

40 candidates were drawn deterministically from the 177 single-chemical single-gene candidates and **read by hand**: `bench/extract/effect_size_gold.yaml`. There was no ground truth before, so every previous claim about extraction quality here — `D-040`'s "2 of 10" included — was an unreproducible sample.

**18 of 40 (45%) carry the right (agent, gene, magnitude, direction); 16 of 40 also get the measurand right.** Roughly double the snippet route, and nowhere near a gate: shipping it would fabricate a majority of Slot 2 fills. The 22 wrong rows fall into five classes, and the distribution is nearly flat:

| class | n | example |
|---|---|---|
| `agent_measurand_swap` | 5 | PMID 36290749: Ang II is the agent, urinary 8-OHdG the measurand; the extractor reverses them |
| `another_agent_owns_the_number` | 5 | PMID 36164564: AngII causes the 400% rise in MAPK phosphorylation, losartan blocks it |
| `not_an_effect_size` | 5 | PMID 25048368: 32 is the standard deviation of `201+-32%`; PMID 33546433: 90% is the D2O concentration |
| `measurand_is_not_a_gene_product` | 5 | PMID 33568757: the measurand is gastrocnemius muscle mass and `PDK1KO` is a genotype |
| `agent_is_a_control_or_not_a_compound` | 2 | PMID 24555568: `Scr` is the scramble-siRNA **control**; the agent is WNK1 siRNA |

**Every one of those is a question about the sentence's experimental structure** — which noun was administered, which number is a dispersion statistic, whether the thing measured is a gene product. No pattern answers them, because the answer is not near the number. A model reading the sentence can, and the checks that make it safe are deterministic. So `D-040`'s recommendation is confirmed *with a baseline to beat* rather than asserted.

### Three things found by tests failing on a real fixture

The fixture is raw API JSON, per `D-038`. All three would have shipped against struct literals.

1. **PubTator's tagger missed the gene in the sentence that carries the number.** In PMID 22028826's figure caption `utrophin` occurs at offsets 154, 441, 586, 733 and is annotated at **441, 586, 733 — not 154**, the one inside "1.8-fold increase in utrophin A mRNA". Every chemical mention in the same caption was annotated. A gate requiring an annotated gene in the sentence **discards the known-answer case for `OQ-13`**. Hence `Grounding`: `AnnotatedHere` or `SameFormInPassage`, where the weaker tier resolves an unannotated occurrence against a mention PubTator itself normalised **in the same passage with the same surface form**. The accession still comes from PubTator; what is relaxed is only that it marked this occurrence. Aggregate recovery is small — 36 gene and 62 chemical cases of 407 — and it includes the one case we most care about. Both figures are reported because the average and the case disagree.
2. **One word in one paper resolves to two species' accessions.** `Utrophin` in the title is NCBI **7402** (human *UTRN*); `utrophin` in the abstract, figure, results and discussion is **22288** (mouse *Utrn*), because the experiments are in C2C12 mouse myoblasts. Resolving the gene by symbol returns the human accession for a mouse assay. The accession has to come from the mention that was quoted — invariant 3, sharpened: not merely "a symbol is not an identity" but "a symbol is not an identity *even within one paper*". Resolution is therefore passage-scoped.
3. **`-` is not an accession.** PubTator writes the string `"-"` for a mention it recognised and could not normalise: **148 of 741 chemical mentions in candidate sentences (20.0%)**. The parser was passing it through as an identifier, which is how a tagged phrase like `ss-adrenergic` — not a compound at all — acquires one. Now `None`, and the funnel drops from 458 candidates to **407**. Five gold rows stop being proposed, **two of them labelled usable**: a correct extraction with no compound accession is still unemittable, because invariant 7 says a name is not a fallback. Both readings of the baseline are kept and they agree: 18/40 (45.0%) over everything sampled, 16/35 (45.7%) over what the corrected funnel still proposes.

### What shipped, and what deliberately did not

Shipped: `crates/sources/src/bioc.rs` (the BioC full-text client: `Section`, `AnnotationKind`, `Grounding`, offset-grounded mentions, `locate_verbatim`), `pmcid` on `SearchHit`, `urls::export_biocjson`, `dr pubtator fulltext <PMID> --full`, the hand-labeled gold set, two probes under `bench/extract/`, and 19 tests. Responses cache under `.dr-cache/pubtator/<date>/` like every other retrieval (invariant 4).

`parse_biocjson` **fails** rather than degrades when a mention's recorded text is not at its recorded offset, or when the reported length disagrees with the byte length. Across 68,385 annotations in 120 articles the offsets matched in 100% of cases and **0** passages held a non-ASCII byte — PubTator normalises `μM` to `muM` and `±` to `+-`, so character and byte offsets coincide. That is a measured property of today's responses, not a guarantee, and a silent drift would attach a valid accession to whatever words sit at that index: a confident claim built from a correct source read wrongly, which is the most dangerous shape of bug this project has.

**Not shipped: nothing touches Slot 2.** At 45% precision this route would fabricate the majority of its fills, and `CLAUDE.md` is explicit that a fabricated effect size is the single easiest way to destroy the project's value. `MeasuredEffect` is unchanged and no `Candidate` can be built from an extracted sentence. Also unmeasured: whether a model does better on these 40 rows. That is the next measurement, not a prediction.

**A `Measurand` type is now justified and is not yet built.** 152 of 869 distinct (pmid, chemical, gene) pairs carry more than one magnitude and 62 of those differ only by measurand, so a pair without one has contradictory effect sizes — and the probe's keyword guess gets the known-answer case wrong, calling 1.2-fold protein "mrna" because the word appears in a trailing clause. It belongs on `MeasuredEffect` as a builder, taken from the extractor's quote and checked against it, when there is an extractor to take it from.

**Decided 2026-10-30.** `OQ-13` stays open. The retrieval half is closed; the extraction half has a target, a gold set and five named failure classes.

**Reverses if:** PubTator's export endpoint changes its offset convention or starts emitting non-ASCII (the parser fails loudly, by design); or a measured model-extraction run on the gold set lands low enough that the whole extract-and-cite route is the wrong answer, in which case `OQ-13` becomes "a human reads the paper", which is what the two anchors already are.

---

## D-040 — `OQ-13` and `OQ-14` are scoped with numbers, and neither is closed by code

**Measured 2026-10-30.** Asked to work both in parallel. They are the two slots `D-037` found **jointly** binding — Slot 2 and Slot 3 each unfilled on **449 of 449** eligible candidates — so an emission needs both, and this session's job was to find out what each actually requires. The answer is different for each and neither is a code change.

**Nothing in the pipeline changed.** Two throwaway probes were added under `bench/extract/`, which is the third Python exemption; nothing imports them and they produce no score the pipeline consumes.

### `OQ-13` — deterministic extraction gets *what changed* right and *what changed it* wrong

> **Corrected 2026-10-30 by `D-041`, same day.** The conclusion below — that the
> agent side fails and the answer is a model that extracts and cites — survives
> and is now measured against a hand-labeled gold set. **The funnel below does
> not.** "21,086 cached PubTator documents" is 21,086 result *records* holding
> **4,134 distinct PMIDs**, of which **0** carry an abstract: every sentence it
> parsed was a one-sentence relevance highlight. The corpus had never been
> retrieved. Over real full text the same filters yield **407** candidates from
> **666** papers rather than 60 from 4,134, and hand-reading 40 of them puts
> deterministic precision at **45%**, not 20%. Read the numbers below as a
> measurement of `text_hl`, which is what they are.

`python3 -I bench/extract/effect_size_ceiling.py`, over 21,086 cached PubTator documents:

| stage | count |
|---|---|
| documents carrying title/abstract text | 21,086 |
| sentences with any quantitative effect statement | 1,147 |
| where the number modifies a phrase that **is a gene** | **73** |
| after rejecting negation wording and chemical-free sentences | **60** |

The strict pattern was necessary and is not sufficient. On loose in-sentence co-occurrence, **96.8%** of quantitative sentences name both a gene and a chemical — and the attributions are mostly wrong. PMID 2879843 reads *"**Neither** dibutyryl cAMP **nor** glucocorticoids affected glucagon mRNA, while inducing a 5-fold increase in **somatostatin**"*, from which a co-occurrence extractor reports a 5-fold increase in glucagon: the inverse of the sentence, on a gene the sentence says was unaffected.

Requiring the gene to be the subject of the change fixes the gene side. **It does not fix the agent side**, and that is the finding. Hand-read of 10 of the 60, of which 2 are usable:

- **Correct**: PMID 20109533 `memantine → SERPINF1 3.5-fold` (*"PEDF mRNA expression increased significantly by 3.5-fold at 1 day after the injection of memantine"*), and PMID 22028826 `nabumetone → UTRN 1.2-fold`. The second matters: **UTRN is the target Layer 1 ranked first for BM-M001 (Duchenne)** and nabumetone is an approved NSAID, so that is precisely the Slot 2 evidence that entry is missing.
- **Wrong, each differently**: PMID 15534073 — *"Renal interstitial Ang II increased by 47-fold in response to **LS**, and increased further in response to valsartan"*; the 47-fold belongs to low sodium and the extractor credits the nearest chemical. PMID 10942735 — *"KCC2 cRNA induced a 20-fold increase in … **furosemide-sensitive** uptake"*; the agent is a cRNA injection, the thing that changed is uptake, and furosemide is an adjective. PMID 9453327 — self-referential, ANG II increased by ANG II infusion. PMID 12560337 — *"a 1.9 **+/-** 0.1-fold increase"* extracted **0.1**, the standard deviation; a parsing bug, now repaired in the probe, and a reminder that the magnitude is as easy to get wrong as the attribution.

**Decided: do not ship this into Slot 2.** At roughly 2 in 10 it would put a fabricated effect size behind about four of every five fills, which is the one thing `CLAUDE.md` says destroys the project's value — and it is `D-033`'s error a third time, a number sitting near the right words taken for the effect that was asked for. The gate holding Slot 2 shut is working.

**What the numbers argue for** is the route invariant 5 already permits: *"models retrieve, extract and critique … may propose a claim only by citing a retrieved source."* Causal attribution inside a sentence is extraction, not scoring. That is what `sidecar/paperqa/` was reserved for and what `D-021` closed as moot — a decision made on two anchors whose papers a human had already read, so it never tested extraction, which is why `D-031` reopened it. `OQ-13` stays open, now with a ceiling and a named first test case: **nabumetone → UTRN on BM-M001**, where the right answer is known and hand-checkable.

### `OQ-14` — the experiment does not exist

`python3 -I bench/extract/tissue_signature_ceiling.py`, over 477 cached SigCom LINCS files and 285 co-located (tissue, cell, perturbation) records:

| tissue | signature records |
|---|---|
| lung | 58 |
| breast | 53 |
| prostate gland | 37 |
| blood | 33 |
| … | … |
| **central nervous system** | **14** |
| **skeletal muscle** | **0** |

- **Skeletal muscle: 0 records.** Not scarce — absent.
- **Brain/CNS: 19 records, 4 distinct perturbations, 1 named compound** (`dehydrocholate`, not a plausible candidate for either anchor phenotype). The other three are screening-library identifiers, which invariant 7 rejects anyway.

The cached LINCS panel is a cancer-cell-line panel, and **the two tissues this project is built around are the two it has least of.** No parser and no gate change closes that; it is the absence of an experiment. `OQ-14` is therefore confirmed as a **data-acquisition project**, and `OQ-9`'s proposed non-fitness paralog assay in a disease-relevant cell model is the thing that would settle it — the same conclusion `D-030` reached from the Layer 1 side, arriving here independently.

`CLAUDE.md`'s standing rule holds and is now measured rather than asserted: **do not relax Slot 3 to make the benchmark emit.** Slot 3 is right and the evidence is missing.

### Why this is a result and not a non-delivery

`D-037` built the eligible-population tally specifically to choose between these two projects, and found they were jointly binding, so the choice was false. This session asked the next question — what does each one cost — and the two answers are not symmetric:

- `OQ-13` has a **method** problem with a reachable answer: one sidecar, one contract, and a first test case whose correct output is already known.
- `OQ-14` has a **data** problem with no answer short of running an assay.

So they are not two halves of one project and should not be funded as one. **`OQ-13` is the one to do first**, not because it unblocks emission on its own — it cannot, Slot 3 still blocks all 449 — but because it is the only one of the two whose cost is a week rather than a wet lab, and because until Slot 2 can be filled there is no way to tell whether Slot 3 is the *last* thing missing or merely the next.

**Reverses if:** a tissue-matched source other than LINCS turns up for either anchor tissue, which would move `OQ-14` from data acquisition back to integration. Nothing in the cache suggests one.

### Measured

No pipeline change, so no benchmark re-run and no metric claim. 322 tests still pass, clippy clean, fmt clean. Both probes are reproducible from the live cache and print their own funnels; neither writes to the cache or to any report.

---

## D-039 — A phenotype family is a category, and a treatment is not a trigger

**Decided and implemented 2026-10-30**, resolving `OQ-6` and `OQ-20`. They are one record because neither ships alone: `OQ-6`'s fix is what creates `OQ-20`'s problem.

### `OQ-6`: the typed signal was already in the case files

`derive_phenotype_hazard_keywords` covered the seizure and myopathy families, triggered by disease-name substrings, gene symbol, tissue and four HPO codes. `D-038` measured the cost: on the malignant-hyperthermia entry, **desflurane, isoflurane and sevoflurane all cleared Slot 4** — three canonical triggering agents — because the scan was searching their labels for `myopathy` and `rhabdomyolysis`.

The part that makes this a `D-028`-shaped defect rather than a missing feature: **`bench/cases/bench_ryr1_0018493.yaml` has carried `HP:0002047 # Malignant hyperthermia` the whole time.** Across this repo's case files there are **155 distinct HPO accessions** and the gate read **4**, inferring the rest from prose. The cases name their phenotypes in a controlled ontology and the gate guessed. That is invariant 3 — accessions, not strings — never applied to phenotypes.

**Decided:** `dr_core::phenotype::PhenotypeFamily`, seven variants the corpus actually asks for (`Seizure`, `Myopathy`, `MalignantHyperthermia`, `Parkinsonism`, `Thrombosis`, `Cardiomyopathy`, `Arrhythmia`), each owning its hazard terms. `derive_phenotype_families` reads, in order of how much the signal is worth: **HPO accessions**, then **`Tissue` categories** (invariant 6), then disease-name prose last because it is weakest. Keywords are derived from the families and never assembled beside them, so the two cannot disagree — a guard test asserts the delegation.

**MH is its own family, not a myopathy.** It is a pharmacogenetic crisis triggered by specific agents, and the triggering agents name it in `contraindications` while saying nothing about `myopathy`. `HP:0003552` (muscle stiffness) maps to `Myopathy` and deliberately **not** to MH: rigidity is one sign of an MH crisis and on its own it is a myopathy finding, so mapping it would make every myopathy case an MH case.

**Every term is grounded**, with its record count out of 5,902 cached labels in the source comment. `hypercoagulable` and `prothrombotic` were in the first draft and appear in **0** records, so they are not in the vocabulary; a test asserts they cannot return. Bare `rigidity` (316 records) is also absent, because its commonest use is `nuchal rigidity`, which is meningeal rather than parkinsonian. This is `tissue`'s rule: adding a term means having seen it.

### `OQ-20`: and now dantrolene fails

Adding MH terms makes the three triggering agents fail — and **dantrolene** too, which is the treatment for MH and the one labeled positive in BM-M007 that reaches Layer 3. **A hazard rule that vetoes the antidote is worse than no rule**, so `OQ-6` could not ship without this.

The record I wrote opening `OQ-20` proposed consulting the indication to discount a hazard. **Measured, that rule is wrong, and the measurement is the finding.** Clozapine's own `indications_and_usage` reads *"because of the risks of severe neutropenia and of seizure associated with its use"* — a risk statement inside indication text. So "the indication names the keyword" is true for clozapine, and discounting on indication overlap alone would have **cleared this project's canonical seizure hazard**. The 5.3% of labels where a warning keyword also appears in the indication is not a measure of the confound; it conflates at least three unrelated things.

I also tried withdrawal attribution — *"a hazard of stopping the drug is not a hazard of taking it"*, which fits the cannabidiol case that motivated `OQ-20`. **Measured: 4 records, 0.2%, one drug (lidocaine)**, because drugs like cannabidiol have several mentions and only some are withdrawal-related. Skipping the `anti-` compound in cannabidiol's label just moved the match onto a table row labelled `Epilepsy`. That is the keyword-list treadmill, and it is why the rule below is about **sections** rather than words.

**Decided — a conjunction, and both halves are load-bearing.** A hazard match is discounted only when it is **not** a regulatory prohibition **and** the label's own indication names that keyword. `LabelSection::is_regulatory_prohibition()` is true for `boxed_warning` and `contraindications`: those state that the drug must not be used in a situation, and no indication may explain that away. The warnings and precautions sections are mixed prose — hazards, management advice, interactions and efficacy text in the clinical setting the drug is *used in*.

Discounted matches are **reported, not dropped**, with their excerpt and a statement naming why. A reason that exists only as an absence cannot be counted (`D-037`), and the "no warning found" pass evidence now says so explicitly when matches were discounted rather than claiming a clean read it did not perform (`D-034`).

### Why these three labels and not a rule invented first

| drug | phenotype | where named | own indication names it | verdict |
|---|---|---|---|---|
| isoflurane / sevoflurane / desflurane | MH | **`contraindications`** | no | **hazard** |
| clozapine | seizure | **`boxed_warning`** + `warnings_and_cautions` | **yes** | **hazard** |
| dantrolene | MH | `warnings` only | **yes** | discounted |

Clozapine is the one that rules out the simple rule, and it does it twice over: the same label has one discounted match (`warnings_and_cautions`) and one hazard (`boxed_warning`), and the hazard wins. Either half of the conjunction alone gets one of these three wrong.

### Guard tests

`crates/core/src/phenotype.rs` (5 tests): the accession the RYR1 case has always carried resolves; MH is not a myopathy in either direction; an unmapped accession is `None` rather than a guess; every family has grounded lowercase terms and a distinct label; terms measured at zero cannot return.

`crates/layer3/tests/a_treatment_is_not_a_trigger.rs` (6 tests), built from the real label text: a triggering agent stays a hazard, the treatment does not, indication overlap alone must not clear clozapine, a regulatory prohibition is never discounted, the conjunction is pinned over all four combinations, and an **absent** indication section discounts nothing — failing closed is the preferred error.

`crates/layer3/tests/hazard_keywords_come_from_a_tissue_category.rs` gained the assertion that keywords are derived from the families rather than a second list.

**Reverses if:** a family's terms turn out to over-trigger in a way the eligible-population tally shows. `heart failure` (1,298 records) and `arrhythmia` (1,042) are the two broadest and the first place to look.

### Measured

322 tests pass (18 new), clippy clean under `-D warnings`, fmt clean.

**The four MH agents, live.** `dr layer3 direction <drug> --disease "Malignant hyperthermia of anesthesia" --target RYR1`:

```
Sevoflurane   passed: false | High  <- contraindications: "Known or suspected genetic
                                       susceptibility to malignant hyperthermia."
Isoflurane    passed: false | High  <- contraindications, + warnings_and_cautions
Desflurane    passed: false | High  <- contraindications, + warnings_and_cautions
Dantrolene    passed: TRUE  | Low   <- warnings match reported and discounted:
                                       "during the management of malignant hyperthermia"
```

Yesterday all four passed. **Controls hold**: clozapine still fails on its boxed warning, and both anchors still pass the direction check. The anchor benchmark is unchanged — both emit, allopurinol **rank 1**, recall @1 **50.0%** / MRR **0.500**, 0 false positives.

**Third arm of the same-cache A/B.** All three arms on cache date 2026-10-30 with only the binary differing, population identical in every entry (1,936 considered, 449 eligible), so nothing is retrieval drift:

| arm | slot 4 failed / 449 eligible |
|---|---|
| `D-037` (the tally, before the section fix) | 38 — 8.5% |
| `D-038` (sections read correctly) | 146 — 32.5% |
| **`D-039` (seven families)** | **185 — 41.2%** |

**Every headline metric is identical across all three**: 16/16 ran, 0 failed, 100% abstention, 5/0/11, 0 emissions, 19 negatives rejected, 0 false positives, 0 differentiating pairs. Slots 1, 2 and 3 did not move.

**On BM-M007, the labeled pairs came out exactly right** — and these are the only labeled pairs in the whole set whose Slot 4 changed in this arm:

| drug | label | slot 4 across the three arms |
|---|---|---|
| Desflurane | negative | filled → filled → **failed** |
| Isoflurane | negative | filled → filled → **failed** |
| Sevoflurane | negative | filled → filled → **failed** |
| **Dantrolene** | **positive** | filled → filled → **filled** |

Three canonical triggering agents, all curated MATRIX negatives, now rejected by the safety gate on their own `contraindications`; the treatment untouched. This closes the thread `D-020` opened, whose worked example was *"`dr layer3 direction Sevoflurane --disease "Malignant hyperthermia of anesthesia"` returned passed, Low risk for a canonical triggering agent"* — it has taken a fail-closed fix (`D-020`), a section fix (`D-038`) and a vocabulary (`D-039`) to actually answer that command correctly, and the first two were necessary but silent.

**What still has not moved, and why it is the honest headline.** Emissions are 0 in all three arms, because Slots 2 and 3 block all 449 regardless. Slot 4 is now four to five times more discriminating than the instrument could see two days ago and **the benchmark cannot show it**, because `negatives_rejected` was already 19 of 19 and `false_positives` already 0 — earned by the missing-evidence slots. The specificity these three arms bought is real and currently unmeasurable at the aggregate level. `OQ-5` is unchanged.

---

## D-038 — A label section is only as real as the key the API sends

**Decided and implemented 2026-10-30**, resolving `OQ-19` and closing the invariant-6 site `D-032` missed. Opens `OQ-20`.

### What was wrong

`OpenFdaLabel` declared `warnings_and_precautions`. openFDA calls that section **`warnings_and_cautions`**. There is no serde alias, so the field deserialized empty on every modern-format label, and `find_warning_matches` iterated an always-empty vector — while its own doc comment listed the section as scanned and the module doc listed it as a basis for establishing causal drug-induced phenotypes.

Nothing failed. Not a test, not a lint, not a type. The hazard scan returned no matches, which is indistinguishable from a clean label. It survived because every fixture in the suite was a **struct literal**: a struct literal cannot be misspelled against the API, so it tested the scan and never the key.

Measured over 5,902 cached label records:

| section | present | read before |
|---|---|---|
| `adverse_reactions` | 66.5% | opt-in only |
| `contraindications` | 65.0% | yes |
| `warnings` | 57.6% | yes |
| **`warnings_and_cautions`** | **39.0%** | **no** |
| `precautions` | 27.4% | **no** |
| `boxed_warning` | 26.2% | yes |
| `general_precautions` | 13.8% | **no** |
| `warnings_and_precautions` | **0** | yes — the declared field |

**1,472 of 5,902 records (24.9%) carried a seizure or myopathy hazard keyword that the old field list could not see.** Not only the PLR section: `precautions` alone hides one on 371 records, because pre-PLR labels split hazards across WARNINGS and PRECAUTIONS and the second is not a weaker claim. Named instances, every one an antiseizure or myotoxic agent: cannabidiol, pregabalin, phenytoin, topiramate, baclofen, fluoxetine, lithium carbonate, sirolimus, isotretinoin, neostigmine.

### The second defect in the same function

`derive_phenotype_hazard_keywords` decided whether Slot 4 is evaluable at all by testing `tissues.contains("brain")` and `contains("muscle")` on the joined raw case labels — the `contains` **invariant 6** forbids. `D-032` named the invariant and fixed the Slot 3 gate; this site was in the same crate and was missed. It is the more dangerous of the two: an empty keyword list makes Slot 4 fail closed on a drug whose label it never read (`D-020`), and a *wrong* list makes it pass one it read with the wrong words.

It now classifies through `dr_core::tissue`. Two behaviours change, both toward correctness: `central nervous system` derives the seizure family where `contains("brain")` matched nothing, so a LINCS-spelled case stopped failing closed on every compound; and cardiac tissue no longer derives myopathy keywords, because `contains("muscle")` matched `cardiac muscle` and `Tissue::Heart` is a different organ — `D-032`'s own finding, one gate over. A bare `muscle` is `TooCoarse` and derives nothing, where the substring test promoted it to skeletal muscle.

### What was decided

**Read every warning-bearing section the API actually sends, each attributed to its real name.** `LabelSection` gains `WarningsAndCautions`, `Warnings`, `Precautions` and `SafeHandlingWarning`, replacing the single `WarningsAndPrecautions` that conflated two formats under a name belonging to neither. `_table` variants are read under their parent section, since they are the same section's content in table form.

`safe_handling_warning` is **read but reported as its own section**. A hazard to the person preparing a dose is a different claim from a hazard to the patient taking it, and a reader of a Slot 4 verdict has to be able to tell; the house rule is that distinct claims get distinct states rather than being averaged into one.

`indications_and_usage` stays unscanned. That exclusion is the one thing this scan exists to guarantee.

**A drug class name is not a hazard.** With the section readable, `epilep` immediately began matching **`antiepileptic`**. A match preceded by `anti` or `anti-` is skipped. Deliberately **not** a word-boundary rule: a boundary test would also reject `leukoencephalopathy`, `dermatomyositis` and `cardiomyopathy`, trading 19 measured false hazards for an unknown number of missed real ones.

### Guard tests

`crates/sources/tests/every_warning_section_is_read.rs` (8 tests). Two kinds, because two different mistakes were needed:

- **Fixtures in the API's own shape, as raw JSON.** A struct literal cannot catch a misspelled serde key, and that is what this was. One distinct keyword per section, asserted found; `indications_and_usage` asserted never found.
- **A source scan** that fails the build if a `Vec<String>` section is declared on `OpenFdaLabel` and not read by `find_warning_matches`, and a second that fails if a field is named by a key openFDA has never been observed to send — with `warnings_and_precautions` named explicitly so it cannot return.

`crates/layer3/tests/hazard_keywords_come_from_a_tissue_category.rs` (6 tests) pins the contract between the case files and the hazard gate: every GTEx spelling the repo's own cases use must derive the family it means, a LINCS spelling must classify the same way, cardiac must not derive myopathy, an unrecognised tissue must derive nothing rather than a plausible-looking set, and no tissue string comparison may reappear in the gate.

**Reverses if:** openFDA renames a section, which is what this record is about. The guard test's `OBSERVED_SECTIONS` list is the place that finds out.

### Measured

310 tests pass (16 new), clippy clean under `-D warnings`, fmt clean.

**Anchors unchanged.** Live anchor benchmark after the fix: both emit, allopurinol **rank 1**, recall @1 **50.0%** / MRR **0.500**, 1 unlabeled emission (Metformin), 0 false positives — identical to the pre-fix run. Checked before claiming it and over the **full** new section list, not just the one section: allopurinol and metformin carry no seizure or myopathy keyword in any newly-read section, so the dead field was not propping up either anchor emission.

**The decisive single case.** `dr layer3 direction Cannabidiol --disease "CDKL5 deficiency disorder" --target CDKL5` now returns **direction check failed, risk tier High**, citing `warnings_and_cautions` on CANNABIDIOL for the hazard `seizure`. Yesterday it returned a pass, having read a section that was always empty.

**The precision cost, measured rather than assumed.** Of the 1,381 records the section fix newly exposes (warnings-only mode, as Layer 3 calls it): **19 (1.4%)** were the `antiepileptic` artifact and are now excluded; **0** depended on HTML table markup alone; and **47 (3.4%, 6 distinct drugs)** are confounded in a way no keyword rule fixes — see `OQ-20`. The remaining ~96.6% is clean recall the gate could not previously see.

**Controlled A/B on the generated set, which `D-032` requires and this one could finally have.** Both arms on the **same cache date** (2026-10-30) with only the binary differing — the pre-fix arm 04:32–06:22 cold, the post-fix arm 9 minutes warm. The population is identical in every entry (1,936 considered, 449 eligible, per-entry counts equal), so nothing here is retrieval drift.

**Every headline metric is unchanged**: 16/16 ran, 0 failed, 100% abstention, 5/0/11 stage split, 0 emissions, 19 negatives rejected, 0 false positives, 0 differentiating pairs.

**Slot 4's eligible failure rate went 8.5% → 32.5%** — 38 of 449 approved drugs to **146 of 449**. Over everything considered, 1,229 → 1,344. It moved in all 11 `AllWithheld` entries but one (BM-M013, whose eligible population is a single candidate):

| entry | gene | slot 4 failed / 449 eligible |
|---|---|---|
| BM-M020 | SERPINC1 | 14 → **46** of 170 |
| BM-M032 | PLA2G6 | 7 → **40** of 114 |
| BM-M001 | DMD | 3 → **12** of 27 |
| BM-M029 | SLC12A6 | 5 → **12** of 23 |
| BM-M030 | DPYD | 4 → **10** of 33 |
| BM-M011 | CYP27A1 | 1 → **9** of 16 |
| BM-M007 | RYR1 | 3 → **9** of 44 |
| BM-M010 | VHL | 1 → **6** of 13 |

**108 approved drugs whose label warns about the phenotype being treated were being cleared by a check reading a field openFDA does not send.** No other slot moved: Slot 1 stayed 0, Slots 2 and 3 stayed 449 of 449.

**Why no metric moved, and why that is the uncomfortable part.** Slots 2 and 3 already block all 449, so Slot 4 failing four times as often changes no emission decision — it changes what the report says is wrong. The defect was harmless *only* because of an unrelated blockage upstream. If `OQ-13`/`OQ-14` are ever closed, a third of eligible candidates meet a Slot 4 wall that was invisible until today. `D-034` found two gates broken in a way that cancelled out; this is the same shape with the sign flipped — a broken gate concealed by a working one.

**The labeled pair that moved.** BM-M032's **haloperidol** (a curated MATRIX *negative* for PLA2G6 parkinson disease) went `filled` → `filled_but_failed`. Its seizure warning is in **`precautions`** — the pre-PLR section beyond the one `OQ-19` named — and reads *"haloperidol may lower the convulsive threshold"*. Risk tier **High**, on a true hazard, for a drug not indicated for seizures. So a known negative is now rejected by the safety gate on its own merits rather than only by Slots 2 and 3, which is the specificity the aggregate cannot show while emissions are 0.

**The malignant-hyperthermia case did not change, as predicted.** BM-M007 still withholds desflurane, isoflurane and sevoflurane with Slot 4 **`filled`**. Isoflurane's label names malignant hyperthermia 13 times in `contraindications` and `warnings_and_cautions`, both of which are now read — the scan passes because it is searching for `myopathy` and `rhabdomyolysis`. **The section was the wrong place and the words are still the wrong words**; that half is `OQ-6`, and it is now measured rather than inferred. Three canonical triggering agents clearing Slot 4 on an MH case is the concrete cost of a hazard table that covers two phenotype families.

**`OQ-20`'s confound is not exercised here.** None of the 6 drugs whose own indication names their hazard keyword — cannabidiol, phenytoin, phenytoin sodium, pregabalin, two topiramate labels — appears anywhere in the generated set's labeled pairs. Their incidence among the 146 eligible Slot 4 failures is **not measured**: the bench report carries per-slot aggregates, not the withheld candidate names, so the 3.4% bound above is over cached label records and is not a claim about this run.

---

## D-037 — A slot has three states, and the tally is reported over the eligible population

**Decided and implemented 2026-10-30**, fixing `D-035` and resolving `OQ-17`. Promotes the `TissueMatch` pattern (`D-032`) to the slot contract itself.

### Why this was the next thing built rather than `OQ-13` or `OQ-14`

Those two are the real blockers on emission and both are weeks of work: extracting effect sizes from primary literature, or obtaining signatures in brain and skeletal muscle. The only instrument for choosing between them is the per-slot abstention tally — and it was wrong in three ways at once:

1. **It could not see a Slot 4 failure** (`D-035`). `missing()` asked whether a verdict existed; `build()` asked whether it passed.
2. **It could not see a `NotApproved` rejection.** `D-036` made that a non-slot rejection, correctly, and then nothing counted it anywhere — so the gate installed the previous day was invisible to every metric.
3. **Its denominator was the wrong population.** On BM-M011, 43 of 59 considered candidates are not approved drugs. "Slot 3 blocked 1,242 of 1,242" is a true count of what the gate did and a misleading guide to the constraint, because most of that population was never eligible on identity grounds.

Choosing between two expensive data projects on that tally is the `D-019` population error in a new costume, which is now its fourth appearance. So: repair the instrument, then read it, then choose.

### The three states

`SlotState` is `Unfilled | Filled | FilledButFailed { failure }`, and only `Filled` satisfies invariant 1. The alternative considered and rejected was to report `Slot::SafetyDirection` as *missing* when the verdict failed: that conflates "no verdict" with "a verdict that failed", which is the very collapse this defect class is about.

The other candidate design was to leave slots binary and put the failure in a separate rejection list beside `NotApproved`. Rejected because a reader of the slot tally would still see `slot4 0` and would have to know to look elsewhere — the same trap, relocated one file over. **A failure of Slot 4 is a fact about Slot 4.**

`FilledButFailed` carries a typed `SlotFailure` (`ProhibitiveRisk` or `DirectionCheckNotPassed`), not a string. A reason that exists only as prose cannot be counted, and that is precisely what `D-035` cost: `WithheldCandidate.build_error` was a `String` that said exactly the right thing, and every tally read past it.

`SlotReport` has four **named fields** rather than a `Vec<(Slot, SlotState)>`, so a slot cannot be dropped from a report by forgetting to push it, and the four-slot contract stays visible in the type.

### What is *not* a slot

`NotApproved` stays a non-slot rejection, per invariant 7: the evidence can be complete and the thing still not be a drug. It is now counted as a **population split** instead — `AbstentionStage::AllWithheld` carries `considered`, `eligible` (approved drugs only), and the slot tally **twice**, once over each. `not_approved()` is derived from the two counts rather than stored, so the three figures cannot drift apart.

The eligible tally is the one that answers *"what would it take to emit something"*, because every candidate in it is a drug a clinician could prescribe. The undifferentiated tally is kept for run-to-run comparison and is explicitly documented as not that figure.

`SlotCounts` is `{ unfilled, failed }` and `SlotTally` carries its own `population`. A count without its denominator is the error `D-019` made and `D-031` repeated, and this struct is now reported twice over two different populations — a reader who loses track of which is which would get a wrong answer rather than no answer.

### Two smaller things fixed in passing, both the same class

- **`WithheldCandidate.direction_check_passed` was `unwrap_or(true)`** on an absent verdict. So the withheld record reported a *passed* direction check for exactly the case `D-034` existed to catch. The field is deleted; `slots.safety_direction` answers the question without a default.
- **The clozapine fixture in `crates/bench/src/metrics.rs` asserted an *unfilled* Slot 4.** Clozapine's Slot 4 is filled and failed — its label carries the seizure warning, which is why it is withheld. The fixture had made the same collapse the report made, which is part of why the report's version survived review.

### `OQ-17` resolved: an empty 200 is retried, and never cached

A zero-length body with a `200` status now joins the retry set and, if it never clears, returns `FetchError::EmptyBody { url, attempts }`. Restricted to status 200: a `204 No Content` is an answer and its empty body *is* the answer, so retrying it would be the mistake `status_is_retryable` exists to avoid. A **non-empty** body we cannot parse is still not retried — that is `Malformed`, and almost certainly our bug, which is `D-029`'s "a 404 is an answer" argument run in the other direction.

The second half matters more than the retry. **`Cache::put` writes whatever it is handed and `Cache::get` serves a zero-length file back as a cache hit**, so one empty body would have been frozen into that cache date and re-served for the rest of the day — a transient outage turned into a permanent provenance record. `get` and `post_json` reach `put` only on success, so returning an error is what keeps the cache clean; a test now asserts no file is written. Verified across 24,092 cached responses: **0 are zero-length**, so no such entry is currently poisoned. Whether one was written on 2026-10-29 and later aged out with its date cannot be determined after the fact, and is not claimed here.

### Guard tests

`crates/core/tests/a_failed_slot_is_not_a_filled_slot.rs` (8 tests) asserts the reporting contract rather than the gate: both blocking states are visible as that slot's own event, a prohibitive tier and a failed direction check agree between `slot_report()` and `build()`, no verdict at all is `Unfilled` and not `FilledButFailed` (the reverse collapse — "we have no information" reported as "the drug is unsafe"), and an unapproved compound blocks **no** slot.

`crates/bench/tests/the_tally_asks_the_whole_question.rs` scans `crates/bench/src` and fails if a slot figure is built from `unfilled()` alone, or if `classify_abstention` stops consulting `is_approved()`. The named-method trap is what happened here: `missing()` was a reasonable name for what it did and an unreasonable name for what it was used for.

**Reverses if:** nothing about the states. If `OQ-15` is revisited and monograph drugs become emittable, `eligible` changes its predicate — which is a one-line change by construction, and the reason `RegulatoryStatus` has five states.

### Measured

296 tests pass (17 new), clippy clean under `-D warnings`, fmt clean.

**Anchor benchmark unchanged**: both anchors emit, allopurinol recovered at **rank 1**, recall @1 **50.0%** / MRR **0.500**, 1 unlabeled emission (Metformin, on an entry that carries no labels), 0 false positives. Not *byte*-identical this time and cannot be — `AbstentionStage` and `PairOutcome` both changed shape, so the JSON differs by construction. What is asserted is that no metric moved, which is the claim that matters; the diff was read rather than hashed.

**A real case, rendered.** `dr layer3 run cases/cdkl5_n1.yaml` on `pinitol` now prints:

```
x pinitol -> CDKL2 | Engine S (SigComLincsL1000) | slot4=failed |
    candidate withheld; 2 of 4 slots unfilled: compound -> target effect, tissue/context plausibility
  slots: 3 of 4 slots blocked: compound -> target effect: unfilled;
         tissue/context plausibility: unfilled; safety direction: failed (direction check did not pass)
```

Two of four by the old count, **three of four** by the new one. `build()` still reports the unfilled slots first, which is right — the missing evidence is the more actionable finding — and the slot line no longer lets the third blocker go unmentioned. Pinitol has no SPL label, so its Slot 4 fails closed per `D-034`; before today that was true and invisible in every aggregate.

### The generated set, read through the fixed instrument

Live run 2026-10-30, 04:32–06:22 (1 h 50 m, cold cache date), `--structures` and `--redundancy` both passed per `D-028`.

**No metric moved.** 16 of 16 runnable entries ran, **0 failed**; abstention **16 of 16 = 100%**; stage split **5 `NoTarget` / 0 `NoCompound` / 11 `AllWithheld`**; **0 emissions**, 0 unlabeled emissions; 19 negatives scored, **19 rejected, 0 false positives**; recall 0% with an empty `positive_ranks`; 0 differentiating pairs; `hazard_keywords_missing` false on all 16, as `D-031` predicted it must be by construction. `D-037` changed what the report can say, not what the pipeline concludes.

**The population split, which was invisible before today.** Across the 11 `AllWithheld` entries: **1,936 considered, 449 eligible, 1,487 (76.8%) not approved** and therefore never emittable however good their evidence (invariant 7). Per slot, as `unfilled`/`failed`:

| slot | over all 1,936 considered | over the 449 **eligible** |
|---|---|---|
| 1 target justification | 0 / 0 | **0 / 0** |
| 2 compound → target effect | 1,936 / 0 — 100% | **449 / 0 — 100%** |
| 3 tissue/context | 1,933 / 0 — 99.8% | **449 / 0 — 100%** |
| 4 safety direction | 0 / 1,229 — **63.5%** | **0 / 38 — 8.5%** |

**BM-M011 reproduces the hand measurement exactly**: 59 considered, 16 eligible, 43 not approved, **36 Slot 4 failures** — the same 43 and the same 36 that `D-036` and `D-035` recorded by hand, now produced by the instrument.

Four things follow that could not be said yesterday:

1. **Slot 1 blocks nothing, and that is now measured rather than assumed.** `CLAUDE.md` carried "Slots 1 and 4 blocked none" as a withdrawn sentence and noted the Slot 1 half was never tested. It is 0 of 449 on the eligible population and 0 of 1,936 overall.
2. **Slot 4's headline number is a population artifact.** 63.5% over everything considered, **8.5%** over actual approved drugs. The 1,191-failure difference is overwhelmingly compounds with no SPL label, failing closed per `D-034` — correct behaviour, and not a statement about drugs. Quoting 63.5% as "the safety gate is the problem" would be the `D-019` error a fourth time, which is exactly what this record exists to prevent.
3. **`OQ-13` and `OQ-14` are both binding, on every single eligible candidate.** Slot 2 is unfilled on 449 of 449 and Slot 3 on 449 of 449. The question "which one is binding" has no answer because neither is *separately* binding: closing either alone moves emissions from 0 to 0. That is a different finding from the one this record went looking for, and it is the honest read of the instrument.
4. **The only three Slot 3 fills in the entire run went to compounds that are not drugs.** Slot 3 is 99.8% over all considered and 100% over eligible — the 3-candidate gap is BM-M011, BM-M029 and BM-M032 contributing one each, and all three are rejected by invariant 7. Every tissue-context fill the run produced was on something unemittable.

**Candidate counts are not comparable to the 1,242 figure in `CLAUDE.md`** and no attempt is made to compare them. 1,936 on a cold cache date against 1,242 on another is `D-032`'s cross-date problem: BM-M020 alone contributes 764 and BM-M032 568. Without a same-cache control arm the delta measures retrieval drift and code change together, so only the within-run ratios above are quoted.

---

## D-036 — A candidate is a resolved, approved drug, not a string

**Decided and implemented 2026-10-29**, closing `D-034` item 2 and implementing `OQ-15`. Extends invariant 3 from genes to compounds.

### What was wrong

`Candidate.compound` was a `String`. Nothing anywhere asked whether the string named a drug. `D-034` found the consequence: `BRD-A32241587`, `PD-0325901` and `BRD-K36651625` emitted as full four-slot candidates, two of them Broad screening-library identifiers naming no marketed substance, against a project premise of **already-approved drugs**. The only predicate called `is_approved` lived in `dr_layer2::pathway`, where it weighted a confidence score and sorted a list; it gated nothing, and Engine S had no clinical-stage field at all.

### "Has an FDA label" is not "is approved", and that was the surprise

The expectation going in was that this gate mainly rejects `BRD-…` identifiers. Measured over the 1,705 cached OpenFDA SPL responses that carry results:

| | count | share |
|---|---|---|
| `ANDA…` approved generic | 769 | |
| `NDA…` approved new drug | 363 | |
| `BLA…` / `BA…` / `BN…` licensed biologic | 32 | |
| **approved, total** | **1,164** | 68.3% |
| `M…` / `part…` / `505G(a)(…)` OTC monograph | 147 | 8.6% |
| **no application number at all** | **394** | 23.1% |

The 394 with no application number are **overwhelmingly homeopathic preparations** — `LACHESIS MUTA VENOM`, `ARSENICUM`, `AGARICUS MUSCARIUS`, `CINNAMIC ACID, PHLORIDZINUM, ARGENTUM`. They carry real SPL labels, so Slot 4 scans them for hazard keywords, finds none, and passes them exactly as it passes allopurinol. **Slot 4 cannot tell a homeopathic product from a drug and was never meant to.** Nothing else was looking.

A monograph is a third thing again: lawfully marketed, genuinely a drug, and not approved via an application. Conflating it with either neighbour is the error this whole class of fix is about, so it gets its own state and its own rejection text.

### The types

`dr_core::compound`, mirroring `gene`:

- **`CompoundAccession`** — `Unii` (10 uppercase alphanumerics), `RxCui` (digits), `Chembl` (`CHEMBL` + digits), each validated. UNII is preferred when resolving because it identifies the *substance*; RxCUI names a clinical drug concept. Measured: 1,215 cached labels carry both, 463 UNII only, 26 RxCUI only, and exactly **1 carries neither** — that one resolves to `Unresolved` rather than being given a product code standing in for a substance identity.
- **`RegulatoryStatus`** — five states, because they are five different claims and four of them are not "no": `Approved { pathway, application_number, accession }`, `MarketedUnderMonograph`, `MarketedWithoutApproval`, `AmbiguousCombination`, `Unresolved { queried_as }`. **Every state that claims the compound exists as a regulated substance holds an accession**, so "resolved" cannot be said without one. `Unresolved` carries the queried string, so "we asked and found nothing" stays distinguishable from "we never asked".
- **`CompoundRef { name, resolved_as, status }`** — `name` is the queried string and stays the pipeline key; `resolved_as` is the matched label's own `generic_name`. Kept apart for the reason `GeneRef` keeps `prior_symbols` apart from `symbol`: what another source calls a thing is useful for matching and is not what the thing is. This also keeps a salt-form match visible — querying `Metformin` matches a label named `METFORMIN HYDROCHLORIDE` — instead of silently re-keying the report, which is what the first cut of this change did.

The gate is in `CandidateBuilder::build`, alongside `ProhibitiveRisk` and `DirectionCheckFailed`, returning `BuildError::NotApproved { reason }`. **It is deliberately not a fifth slot**: invariant 1 is a four-slot contract and an unapproved compound is not missing evidence — the evidence can be complete and the thing still not be a drug. `missing()` is therefore untouched, and a test asserts an unapproved candidate with four full slots reports *no* missing slots.

Ordering is a correctness property, checked last of the three non-slot rejections: a missing slot, a prohibitive risk and a failed direction check are all statements about the evidence or the biology, and must be reported ahead of a statement about the compound's paperwork. A test pins all four orderings.

### Resolution costs nothing extra

`run_direction_check` already fetches the OpenFDA label for Slot 4 and was discarding everything except the warning sections. It now returns `(SafetyVerdict, CompoundRef)` from that same retrieval, so the hazard scan and the approval check are two questions asked of one response and cannot disagree about what the label said. `OpenFdaBlock` gained `unii` and `application_number`, which it had never parsed — `D-034` asserted these were "already in hand" and they were in the *payload*, not in the struct.

A name with no entry in the resolved map becomes `CompoundRef::unresolved`, which cannot be emitted. That is the correct reading and needs no pattern list: a screening-library identifier is not recognised by a rule about its shape, it simply fails to resolve to a drug record. Compare invariant 6's prohibition on hand-rolled keyword lists.

### The combination-product state earns its keep, measured

`parse_best_label` prefers a single-ingredient label among its three results and falls back to a combination when none is. 561 of 1,705 cached labels (32.9%) are combinations, so the fallback is live. In that case `unii[0]` names *one of several* ingredients.

This is not a hypothetical imprecision. Querying **`Cholecalciferol`** matches a 10-ingredient prenatal multivitamin, `ASCORBIC ACID, CHOLECALCIFEROL, .ALPHA.-TOCOPHEROL ACETATE, …`, whose `unii[0]` is `PQ6CK8PD0R` — **ascorbic acid**. Cholecalciferol's own UNII, `1C6V77QF41`, sits at index 1. Taking `unii[0]` would have stamped **vitamin C's accession, with the multivitamin's approval, onto a vitamin D candidate**: a false identity, not a vague one. `AmbiguousCombination` records the label name and ingredient count, blocks emission, and says which substance the approval fails to pin down.

### Measured

**Anchor benchmark byte-identical.** Both anchors still emit, 0% abstention, allopurinol still recovered at rank 1, recall @1 50% / MRR 0.500 unchanged. The anchors resolve from their real cached labels: allopurinol `ANDA075798` / UNII `63CZ7GJN5I`, metformin `NDA208026` / UNII `786Z46389E`. A test asserts both survive the gate, because if that ever fails the gate is wrong rather than the anchors.

Two reporting defects were found by the first run of this change and fixed before measuring anything:

1. `CompoundRef`'s `Display` appends the accession, and `dr_bench` was computing unlabeled emissions from `compound().to_string()`. `ALLOPURINOL [UNII:63CZ7GJN5I]` matches no label, so **allopurinol was simultaneously counted as a recovered positive and as an unlabeled emission**. Now matched on `.name()`.
2. The first cut used the label's `primary_name()` as the compound name, which renamed `Metformin` to `METFORMIN HYDROCHLORIDE` throughout the report and re-keyed it against the labeled set. Hence `resolved_as`.

**On the generated set the gate has long reach.** Of BM-M011's 59 candidates: **16 approved, 34 unresolved, 6 ambiguous combination, 3 monograph** — so **43 of 59 (73%) are not approved drugs**, and 19 of 59 carry a resolved accession at all. Every one of those 43 had been eligible for emission on identity grounds before today.

279 tests pass (7 new in `crates/core/tests/a_candidate_must_be_a_drug.rs`, 10 in the module), clippy clean under `-D warnings`, fmt clean. The guard file pins the three compounds that were actually emitted, both anchors, a homeopathic product, both monograph forms, and the rejection ordering.

### What this does not do

- **"Approved" means US-approved**, because OpenFDA is the source. **Imeglimin** is approved in Japan and has no SPL label, so it resolves to `Unresolved`. It appears in Engine L's literature hits for ADSS1 and is not currently emitted for other reasons, so nothing regressed — but the limitation is real and will matter. Opened as `OQ-18`.
- **It does not decide whether a monograph drug should be emittable.** `OQ-15` said approved only and that is what is implemented; the 147 monograph labels include things a clinician would recognise as ordinary drugs. The state is distinct precisely so that decision can be revisited by changing one predicate. Noted in `OQ-18`.
- **The abstention breakdown still cannot see a `NotApproved` rejection**, for the same reason it cannot see a Slot 4 failure (`D-035`): the per-slot tally counts `missing_slots`, and this is not a missing slot. The per-candidate CSV and the withheld record both carry the status, so the information exists; only the aggregate is blind. Folded into `D-035`'s scope rather than patched separately.

**Reverses if:** `OQ-15` is revisited. The types do not reverse — identity is not a policy question.

---

## D-035 — A Slot 4 failure is invisible in the abstention breakdown

**Found 2026-10-29**, while measuring `D-033`. **Fixed 2026-10-30 in `D-037`**, which took the recommendation at the end of this record.

The `D-034` fix makes Slot 4 fail closed, and emission really is blocked: `CandidateBuilder::build` returns `BuildError::DirectionCheckFailed`. But the abstention breakdown that `D-031` added reports **`slot4 0`** in every entry of the generated set, before and after the fix.

The cause is that `missing()` and `build()` ask different questions:

```rust
pub fn missing(&self) -> Vec<Slot> {
    ...
    if self.safety.is_none() { m.push(Slot::SafetyDirection); }   // "is there a verdict object"
}

pub fn build(self) -> Result<Candidate, BuildError> {
    ...
    if !safety.direction_check_passed { return Err(BuildError::DirectionCheckFailed); }  // "did it pass"
}
```

A failed verdict is still a verdict, so `missing()` calls Slot 4 filled. `classify_abstention` counts `missing_slots`, so the per-slot tally never sees a Slot 4 failure. The tally itself is honest — it does not short-circuit, and it counts each slot across all withheld candidates independently — which is why the zero reads as a fact rather than an artifact.

**Measured on BM-M011** (`dr layer3 run bench/cases/bench_cyp27a1_0008948.yaml --format csv`): of 59 withheld candidates, **36 have `direction_check_passed=false` and not one lists `SafetyDirection` as missing**. The breakdown says `slot4 0`; the truth is `slot4 36`. `BRD-A32241587` is among them — it fails Slot 2 *and* Slot 4, and the report credits only Slot 2.

**This invalidates a claim in `CLAUDE.md` and in `D-031`:** *"Slots 1 and 4 blocked none."* That was read off this counter. It is unsafe for Slot 4 and was never tested for Slot 1. `D-031`'s surviving claims about Slot 2 and Slot 3 are unaffected — those come from `missing_slots` entries that are genuinely absent.

This is the sixth instance of the same defect class — `D-028` (inputs defaulted away), `D-031` (abstention as one bit), `D-032` (tissue as strings), `D-033` (a rank statistic as a fold change), `D-034` (missing label as no hazard) — and the first where the *gate* is correct and only the *report* lies. That is its own hazard: a reader tuning against this breakdown would conclude Slot 4 needs no work.

**The fix is small but wants a decision.** `Slot::SafetyDirection` could be reported missing when the verdict failed, which conflates "no verdict" with "a verdict that failed" — the very collapse this class is about. Better is a distinct state, mirroring `TissueMatch`: a slot is `Unfilled`, `Filled`, or `FilledButFailed`, so the breakdown can say which. That touches `Slot`, `missing()`, `AbstentionStage` and the bench metrics together.

### What was fixed, 2026-10-30

The distinct state, as recommended, after the user chose it over the alternative of putting the failure in a separate rejection list. `SlotState` is `Unfilled | Filled | FilledButFailed { failure }` and `CandidateBuilder::slot_report()` replaces `missing()`; the narrow question survives as `unfilled()`, under a name that says what it answers. Full record in `D-037`, including the second population the same number was hiding.

**Reverses if:** nothing. The measurement is direct and the two methods visibly disagree in source.

---

## D-034 — Nothing checks that a candidate is a drug, and Slot 4 passes for a compound with no label

**Found 2026-10-24**, same route as `D-033`. **Slot 4's fail-closed half fixed 2026-10-29** (see "What was fixed" below); the compound-identity half is still open, and `OQ-15` is now decided.

### Compounds are strings

`dr_core::candidate::Candidate` holds `compound: String`. Genes are `GeneRef` carrying a resolved accession (invariant 3); tissues became `Tissue` categories yesterday (invariant 6); **compounds are bare strings with no identity and no regulatory status** — the same defect a third time, in the one field that names the thing we would hand to a clinician.

The consequence is in the output. `BRD-A32241587` and `BRD-K36651625` were emitted as four-slot candidates for cerebrotendinous xanthomatosis and Parkinson 14. They are Broad screening-library identifiers. They name no drug, resolve to nothing, and cannot be prescribed. This project's premise — `CLAUDE.md`, first line of "What this project is" — is a ranked list of **already-approved drugs**.

`is_approved()` exists, in exactly one place: `crates/layer2/src/pathway.rs:54`, on Engine P's Open Targets candidates. It is used twice, for a confidence weight (0.65 vs 0.40) and a sort key. **It gates nothing.** Engine S — which produced all three emissions — has no clinical-stage field at all, so the information is not merely unchecked, it was never retrieved.

### Slot 4 passes when there is no label

Worse, and the reason this is not just a cosmetic filter. In `evaluate_safety_direction`:

```rust
openfda_label: Option<&(OpenFdaLabel, Provenance)>,
...
if let Some((lbl, prov)) = openfda_label {
    let matches = lbl.find_warning_matches(&kw_refs, false);
    ...
}
```

There is **no `else`**. When no label exists the entire scan is skipped, `direction_check_passed` stays at its initialised `true`, and nothing records that the label was never consulted. The emitted BM-M011 candidate reads `Slot 4 (SafetyDirection): direction_check_passed=true, risk=Moderate`, and its four Slot 4 source tags are all PubTator **gene**-relation URLs. Not one is a drug label. Slot 4 is the *compound's* safety direction and it was satisfied entirely by target-level evidence, for a compound about which nothing whatsoever is known.

This is `D-020` exactly — *"an unevaluated check must never report a pass"* — one branch over in the same function. `D-020` fixed `hazard_keywords.is_empty()` and left `openfda_label.is_none()`. The comment `D-020` left at line 216 even states the general principle before the specific fix. The general principle was written down and the second instance of it was sitting nine lines below.

Note also that the emitted candidate carries a `Moderate` risk tier from five PubTator oncogenic relations on the target we propose to **upregulate**, and still reports `direction_check_passed=true`. Whether a Moderate ceiling should block emission is a separate question from this one and is not decided here.

### What to do

The identity half and the gate half are separable and the second is urgent:

1. **Slot 4 must fail closed on a missing label**, mirroring the empty-keyword branch, with a flag saying the label was never retrieved. This is a bug fix under `D-020`'s own rule, not a new policy.
2. **A compound needs a resolved identity** — `CompoundRef` with a ChEMBL/RxNorm/UNII accession and a regulatory status, by invariant 3's argument. OpenFDA already gives us `application_number`, `product_ndc`, `rxcui` and `unii` and we fetched 1,438 of those records today for Slot 4, so the data is in hand; what is missing is a type that carries it.
3. **Whether non-approved compounds should be emitted at all** is a genuine scope question. **Decided 2026-10-29: approved only.** A candidate must resolve to a drug with regulatory approval; anything else — screening-library identifiers, tool compounds, investigational agents — routes to `proposed_screens` instead. This matches the project's stated premise and is the line that can be defended to a clinician. Note that `is_approved()`'s current meaning (Open Targets `APPROVAL` or `PHASE_4`) is not the same question as "a clinician could prescribe this today", so the gate wants its own definition rather than that predicate (`OQ-15`).

### What was fixed, 2026-10-29

Item 1 only. `evaluate_safety_direction`'s OpenFDA block got the `else` it never had: a missing label sets `direction_check_passed = false` and pushes a flag naming the missing label, mirroring the empty-keyword branch `D-020` added fifteen lines above it.

**Three existing tests had the defect encoded as their expectation**, each passing `None` for the label and asserting a pass — `direction::tests::clozapine_fails_...` (allopurinol and metformin), the `verify_case` end-to-end test (its whole safety map), and the `insta` snapshot. All three now supply label fixtures, so the anchors pass on a label that was read rather than one that was never fetched. The snapshot's module doc had justified `None` as "runs offline", but a label fixture is a literal; determinism was never the reason the label had to be absent.

**The fix exposed a second defect in the same function.** The guard that back-fills `supporting` read:

```rust
if supporting.is_empty() && !hazard_keywords.is_empty() {
```

while its own comment began *"when direction check passed"*. It never checked that, so a **failed** check still recorded `"No phenotype-inducing adverse event or target ceiling violation found for BRD-A32241587 on CYP27B1 against [...]"`. `direction_check_passed` was false by then, but anything reading `supporting` saw clearance — which is exactly `D-020`'s stated objection, and is why its own sevoflurane case leaves `supporting` empty. The empty-keyword path had been fixed and this one had not. Now gated on `direction_check_passed` as well.

The snapshot distinguishes the two unevaluated cases by cause: sevoflurane fails on *no derivable hazards*, `BRD-A32241587` on *no label retrieved*, both with `supporting: []`.

**Measured.** Anchor benchmark **byte-identical** — both anchors still emit, 0% abstention, allopurinol still recovered at rank 1. Neither anchor's Slot 4 ever depended on a missing label, so this is the expected result and not evidence the fix does nothing.

The generated set is where it bites. Run on the same warm cache as `D-032`'s post-fix arm, with this fix as the only code change:

| | `D-032` tissue fix | + this fix |
|---|---|---|
| entries run | 16 | 16 |
| abstention | 81.2% (13/16) | **100% (16/16)** |
| `AllWithheld` | 8 | 11 |
| emissions | 3 | **0** |

**All three of `D-032`'s emissions die on this gate alone.** `BRD-A32241587`, `PD-0325901` and `BRD-K36651625` are screening-library and tool-compound identifiers with no SPL label, so the label was never retrieved and now the slot fails closed. The emission count returning to zero is the correct outcome: those three were never candidates, and the only thing that had been clearing them was a check that reported a pass without running.

255 tests pass, clippy clean.

**Reverses if:** nothing for items 1 and 2.

---

## Open, not yet decided

- **An agent's review of data the software has not seen (OQ-39).** Opened 2026-11-22 by `D-082`. A person can map their own table today. Not built: a model that reads the table's profile and sample rows, proposes the `Mapping` with the column or attached text each choice rests on, and drafts a proposal for a new role when none fits. Decided already: it sees the profile and about 20 rows, or names and types only for a file that may hold patient information; it runs through the signed-in tool the reader uses; it never writes a value, and a person approves. Undecided: how its proposal is scored before it is trusted, since there is no gold set of tables. **Partly closed 2026-11-23:** the mapping proposal is built (`dr_run::review`, `dr data propose`, the Data screen), with a deterministic check in place of a score. Still open: a proposal for a new role, and any measurement of how often a proposal is right.
- **~~The bar between reachable and a delivery gap (OQ-42).~~ Closed 2026-12-11 by the human, the day `D-086` opened it:** there is no bar. Reach is a numeric score, the resulting level as a fraction of the reference level, and `delivery_gap` waits on the measured ceiling.
- **~~A source for approved-dose exposure (OQ-43).~~ Closed 2026-12-12 by `D-087`: the label's peak blood level, by the human's ruling that blood is enough.** Opened 2026-12-11 by `D-086`, when `DoseBasis::ApprovedHuman` had no producer and no record could be reachable. The coverage figures are in `D-087`.
- **The replication rule for the disease-model route (OQ-41).** Opened 2026-12-09 by `D-084`. It has no default and the route emits nothing until it is set: how many independent papers must report an improvement. The team's decision. Opened with a second half, the precision a reader must score on the survey gold set; that half was removed by the human's decision on 2026-12-10 (`D-084`, amended).
- **Whether a survey reading is right (OQ-40).** Opened 2026-12-09 by `D-083`. A survey keeps a model's finding when its quote, cell or column is in the piece shown. Nothing measures how often a kept finding is a true reading of the paper, and a finding read from a figure image alone is checked against nothing. Needs a hand-read set of pieces (text, table, figure) before any reading is used as evidence. **Narrowed by `D-084`:** the scorer and the gold file exist (`dr literature score`, `bench/extract/survey_gold.yaml`); the file is empty, and what is open is a person reading pieces into it.
- **Tissue relevance (OQ-1). Fully resolved 2026-10-22 in `D-024`** — Tahoe expresses all four genes of interest and is usable as a prior; the limit on paralog screens is the fitness readout, not expression. Earlier partial resolution in `D-017`: cancer-line L1000 hits (`tissue_matched == false`) are strictly withheld at Slot 3 (`TissueContext`) and routed to `withheld_candidates` + `proposed_screens`. The Tahoe-100M benchmark in `tahoe_check/` remains scripted for when HuggingFace egress is desired.
- **Transcriptional adaptation as a stratifier (OQ-2).** Whether baseline paralog expression predicts response. Note the X-linked wrinkle: for a heterozygous female with an X-linked gene, "does a functional allele remain" is mosaic and cell-by-cell, so Layer 1 needs an explicit X-linked branch rather than a binary flag (`dr_layer1::case::VariantAssessment` now implements this branch).
- **LGS cohort batch mode (OQ-3).** Not building it yet, but **key the cache by gene, not by case ID** — Layer 1 and Layer 2 are gene-scoped, so batch is nearly free with that one decision and painful to retrofit without it. Ask the Foundation for the gene list before any patient data.
- **Scaling the labeled set past the two anchors (OQ-4).** **Resolved 2026-10-22 in `D-019`** — ClinVar supplies a real, cited variant per disease, so neither hand-curation nor dropping Layer 1a was needed. `bench/labeled_set_matrix.yaml` holds 32 entries (16 runnable), with specificity measurable for the first time. What remains open is narrower and is tracked as **OQ-5** below.
- **~~A paralog screen that covers the anchors (OQ-8).~~ Resolved 2026-10-22 in `D-023`** — the AbbVie 36K screen was obtained; both anchors are in it. What replaces it is `OQ-9`. Original text: opened by `D-022`, and the highest-value acquisition for Phase 2. Dimension 7 is built and works; it has no data for CDKL5/CDKL2 or ADSS1/ADSS2 because the obtainable experimental screen covers 403 cancer-essentiality-selected pairs. Three routes, in order of preference: (1) obtain the genome-scale paralog map (2024 bioRxiv `10.1101/2024.07.16.603642` / 2025 *Cell Reports*) — publisher and preprint server both refused automated retrieval, so this likely needs a human with a browser; (2) DepMap, which `ARCHITECTURE.md` also names and which is registration-gated but bulk-downloadable — note it gives single-knockout dependency, so a pair-level buffering signal from it is **inferred**, tier `InferredFromSingleKnockouts`, never promoted; (3) accept that the anchors need a bespoke assay, which is a real answer and arguably what `proposed_screens` is for. Until one lands, Phase 2's success criterion cannot be met regardless of how much else is built.
- **A paralog redundancy assay with a non-fitness readout (OQ-9).** Opened by `D-023`, **re-grounded by `D-024`**. The original reason given — CDKL5 is not expressed in screened lines — is wrong: A549 expresses it well (baseMean 427). The actual reason is the readout. Every published paralog double-knockout screen scores proliferation, and CDKL5/CDKL2 show no fitness interaction in any of 20 lines, which is uninformative because A549's growth does not depend on CDKL5's neuronal substrates. This is a stronger claim than the original: no further cancer-line screening can resolve it, and expression data cannot detect the problem. The ask is now specific enough to cost: a combinatorial CDKL5×CDKL2 knockout in a neuronal model — the Rarebase NGN2 glutamatergic line `D-017` already uses for isoform resolution is the obvious candidate — with a readout that is not proliferation, since these genes do not control it. This is `proposed_screens` doing its job. Until it exists, dimension 7 for CDKL5 stays honestly `Unscored` and Phase 2's success criterion stays half met.
- **~~Domain-restricted structural comparison (OQ-10).~~ Resolved 2026-10-23 in `D-027`** — the ordering inverted; `D-026`'s finding was an artifact of alignment-length normalisation, and dimension 2 is now domain-restricted. Original text: opened by `D-026`. Whole-protein TM-score ranks CDKL2 *lowest* of CDKL5's family while compact kinases (CDK5, CDK4) rank highest, which is consistent with alignment-length normalisation rewarding proteins that are mostly kinase domain. The test is to score the kinase domains alone — UniProt gives the boundaries — and see whether the ordering survives. If it does, dimension 2 genuinely does not support CDKL2. If it inverts, the whole-protein metric was measuring domain architecture rather than substitutability, and dimension 2 needs to be domain-aware for every multi-domain paralog pair, not just this one. Cheap to test, and it decides how much weight the `D-026` result carries.
- **~~The evidence store (OQ-7).~~ Built 2026-11-16 in `D-069`.** `crates/store` is the `sqlx` + SQLite store `ARCHITECTURE.md` §8 specified: `--store <path>` records every Layer 3 report a run produces, and `dr store` answers "which candidates rested on this PMID", by gene (retired symbols included) and by compound. It is a sink -- nothing a run scores is read back from it. What stays open is the cohort half (`OQ-3`): no batch queries, no cross-run diff, and a store written by a later schema is refused rather than migrated.
- **~~Hazard keywords for diseases outside the anchors (OQ-6).~~ Resolved 2026-10-30 in `D-039`.** Opened by `D-020`. `derive_phenotype_hazard_keywords` covers seizure and myopathy, hand-written for CDKL5 and ADSS1. Slot 4 now abstains outside them rather than falsely clearing, so the gap is safe but it is still a gap: a cardiac, hepatic, renal or haematologic hazard cannot currently be detected at all. The design question is whether to keep a curated table (auditable, narrow, drifts) or derive hazards from the case's own HPO terms through a phenotype→label-term mapping (general, needs its own validation and a source for the mapping). Do not widen the table ad hoc in the meantime — a half-covered table is harder to reason about than an explicit abstention. **Fixed:** `PhenotypeFamily` is seven grounded families and `derive_phenotype_families` reads the **HPO accessions the cases already carry** — 155 present across the repo's case files, of which the gate previously read 4. `HP:0002047` had been sitting in the RYR1 bench case the whole time. The three canonical MH triggering agents now fail Slot 4 on their `contraindications`; dantrolene does not, via `OQ-20`.
- **~~The hazard scan cannot see a modern label's warnings section (OQ-19).~~ Resolved 2026-10-30 in `D-038`.** Opened the same day by reading the generated-set run. `OpenFdaLabel` declares `warnings_and_precautions`; the OpenFDA SPL field is **`warnings_and_cautions`**, there is no serde alias, and so that vector is empty on every modern-format label while `find_warning_matches`' own doc comment names the section as scanned. **Measured over 5,902 cached label records: `warnings_and_precautions` present on 0, `warnings_and_cautions` on 2,301 (39.0%), and 995 records (16.9%) carry a seizure or myopathy hazard keyword that appears only there.** Named: cannabidiol, pregabalin, phenytoin, baclofen, fluoxetine, lithium carbonate, sirolimus — every one an antiseizure or myotoxic agent whose warning Slot 4 is currently blind to. The fix is one line; what makes it a question rather than a patch is what it does to the benchmark, because it can only ever make Slot 4 **fail more** candidates, and the three emissions `D-034` removed were removed for the same kind of reason. Checked first: **neither anchor is affected** — allopurinol and metformin carry no such keyword in `warnings_and_cautions`, so the field name is not propping up either anchor emission. Decide with `OQ-6`, since both are about whether Slot 4 is reading the right words in the right place; and note the related invariant-6 violation at `crates/layer3/src/direction.rs:149–152`, where `derive_phenotype_hazard_keywords` still tests tissue with `contains("brain")` / `contains("muscle")` on raw case strings and thereby decides whether Slot 4 is evaluable at all. **Fixed:** every warning-bearing section openFDA actually sends is now read and attributed to its real name, `precautions` and `general_precautions` among them (371 and 113 records hid a hazard there); the matching rule skips `anti`-prefixed class names; and the invariant-6 `contains` in `derive_phenotype_hazard_keywords` is gone. Anchors unchanged, cannabidiol now fails closed for a CDKL5 case. What it exposed is `OQ-20`.
- **~~A drug indicated for the phenotype warns about the phenotype (OQ-20).~~ Resolved 2026-10-30 in `D-039`.** Opened by `D-038`. Slot 4 asks whether a label warns about the phenotype being treated; it cannot tell *“causes X”* from *“is used for X and warns about stopping it”*. **Measured: 47 of the 1,381 records the `D-038` fix newly exposes (3.4%), across 6 distinct drugs — cannabidiol, phenytoin, phenytoin sodium, pregabalin and two topiramate labels — name the hazard keyword in their own `indications_and_usage` as well.** Cannabidiol is the worked case: its `warnings_and_cautions` hit is *“withdrawal of EPIDIOLEX should be gradual to minimize the risk of increased seizure frequency and status epilepticus”*, which is a real labeled risk and not evidence that the drug causes seizures. The module doc already names this trap for `indications_and_usage` and refuses to scan it; the warnings sections carry the same confound and cannot simply be dropped. **No keyword rule fixes this** — skipping `anti`-compounds moved the cannabidiol match onto a table row labelled `Epilepsy`, which is the indication population. That is the keyword-list treadmill `CLAUDE.md` warns about, so the next attempt should not be another string rule. Options: consult the compound's own indication to *discount* a hazard (never to create one), require the match to sit in a causal construction, or carry the confound as a distinct `RiskTier`/`SafetyVerdict` state so the reader sees “warned, and indicated for it” rather than a bare veto — the `TissueMatch` and `SlotState` precedent. Until it is decided these 6 drugs fail closed, which is the preferred error direction and still the wrong answer. Decide with `OQ-6`, since both are about Slot 4 reading the right words. **Resolved, and the figure above is withdrawn.** The 3.4%/47-record number measured keyword co-occurrence between a warning section and `indications_and_usage`, which is not the confound: clozapine satisfies it because its indication text reads *“because of the risks of severe neutropenia and of seizure associated with its use”*, so a rule built on it would have cleared the canonical seizure hazard. Withdrawal attribution, the other candidate, is **4 records (0.2%, lidocaine)**. The rule that works is about **sections**: discount only a match that is not a regulatory prohibition (`boxed_warning`/`contraindications`) **and** whose keyword the label's own indication names. Discounted matches are reported, not dropped. See `D-039` for the three labels that decided it.
- **~~Burst tolerance against upstream REST hosts (OQ-11).~~ Resolved 2026-10-23 in `D-029`** — retry with exponential backoff; a concurrency cap was the wrong fix because requests are sequential, and a stale-cache fallback was rejected as it would break invariant 4's meaning. Original text: opened by `D-028`. `dr_sources::http` issues requests as fast as the task graph produces them, with no retry, no backoff and no inter-request delay. Three live runs of the identical 16-entry generated set on 2026-10-23 ran **0, 14 and 15** entries, every failure at the first HGNC call, where the same set completed 16 of 16 on 2026-10-22; a single `curl` to a failing URL returns 200 in 1.3 s. The 2-entry anchor set always completes. Nothing in the report distinguishes "this gene has no paralogs" from "the host dropped the connection" except the `FAILED` status, which is at least honest. The question is which of retry-with-backoff, a concurrency cap, or a politeness delay is appropriate per host, and whether the cache's `(source, query, date)` key should be allowed to serve a stale-but-dated entry when the live host refuses — the latter touches invariant 4 and must not be decided casually. Blocks cohort-scale work (`OQ-3`) and any generated-set result.
- **~~Whether a non-approved compound may ever be emitted (OQ-15).~~ Decided 2026-10-29: approved only** — a candidate must resolve to a drug with regulatory approval, and anything else routes to `proposed_screens`. What remains is the implementation, not the policy: `is_approved()`'s current meaning (Open Targets `APPROVAL` or `PHASE_4`) is a different question from "a clinician could prescribe this today", so the gate needs its own definition, and it wants deciding alongside `CompoundRef`'s identity vocabulary (ChEMBL, RxNorm or UNII) since the gate and the accession want the same source. Original text: opened by `D-034`. A screening-library ID is clearly not a candidate. A phase-3 investigational drug is arguably a legitimate `proposed_screens` entry rather than an emitted candidate, and an approved drug outside its label is the whole point of the project. The boundary needs drawing before the filter is written: `is_approved()` currently means Open Targets `APPROVAL` or `PHASE_4`, which is a different question from "a clinician could prescribe this today". Decide it alongside `CompoundRef`'s identity vocabulary (ChEMBL, RxNorm or UNII), since the gate and the accession want the same source.
- **~~"Approved" currently means US-approved, and the monograph boundary is undecided (OQ-18).~~ Decided 2026-11-06 by the human, implemented in `D-056`:** **non-US approvals resolve and may be emitted; OTC monograph products stay non-emittable.** `RegulatoryStatus::ApprovedOutsideUs` carries the jurisdiction and is admitted by the emission gate, `is_emittable()` is kept separate from `is_approved()` so the three callers asking about FDA approval were not silently moved (`D-034`), and EMA's centralised medicines report is the source, loaded from a path because EMA publishes no per-query API. Measured: eligible population 453 → 471 on the generated set with only `--ema` differing, every METRICS line identical, anchors unchanged. **It did not fix imeglimin** — never filed centrally, so still `Unresolved` (`OQ-25`). Original text: opened by `D-036`; the gate resolved against OpenFDA SPL labels, so a drug approved only outside the US resolved to `Unresolved` and could not be emitted, and a repurposing project that silently excludes non-US approvals was making a scope claim it had not stated.
- **~~A route to real per-gene L1000 fold changes (OQ-16).~~ Closed 2026-11-13 in `D-066`** — level 3 is the only fold change L1000 holds, it does not replicate in neuron or muscle cells, and the human decided not to build a route on it. Slot 2 for brain and muscle cases stays with the literature (`OQ-13`), hand-read papers (`OQ-24`) and direct screens. Original text: opened by `D-033`'s fix. Slot 2 no longer accepts the rank statistic, so Engine S can now fill Slot 2 only from a direct screen — which for the anchors means the one Rarebase NGN2 dataset. L1000 level-5 signatures do hold per-gene z-scores, but at no endpoint `dr_sources::lincs` speaks to (`entity_by_symbol`, `enrich_rank`, `signature_by_id`), and 0 cached responses contain a magnitude field of any kind. The question is which route to add — the CLUE API, which needs a key and has its own terms, or bulk GCTx level-5 matrices, which are large but are files and fit `D-029`'s cache contract poorly since they are not per-query. Note the `lm=0,bing=1` tier for our paralog targets applies on top, so even a real number is an inference tier and must be labelled as one. This is `OQ-14`'s sibling: `OQ-14` asks for a tissue L1000 cannot supply, `OQ-16` asks for a magnitude L1000 can supply but not through this door. **Do not reinstate the rank statistic while this is open** — a compile error now prevents it, and the guard test in `crates/layer2/tests/rank_statistic_is_not_an_effect_size.rs` prevents the source from drifting back. **Narrowed 2026-11-06 by `D-059`:** SigCom's `persistent_id` resolves to a per-signature level-5 file, fetchable per query (217 KB, 12,327 genes), but its values are characteristic-direction coefficients, which give a direction and not an amount. They can serve calibration and Slot 3; they cannot fill Slot 2. So this question is now specifically about a *fold change*, which neither those files nor GEO's level-5 z-score matrices provide. **Measured 2026-11-08 by `D-066`:** level 3 is the only fold change L1000 holds, and in NEU, NPC and SKB two halves of one experiment disagree on it by a median 2.4-fold for approved drugs, so building a Slot 2 route on it is not recommended.
- **~~An empty 200 from SigCom is not retried (OQ-17).~~ Resolved 2026-10-30 in `D-037`:** an empty body on a `200` joins the retry set and, if it never clears, returns `FetchError::EmptyBody { url, attempts }`; a **non-empty** body we cannot parse is still not retried, because that is `Malformed` and almost certainly our own bug. The second variant in the original question is the one that was built. Found while fixing it: `Cache::put` writes whatever it is handed and `Cache::get` serves a zero-length file back as a **hit**, so an empty body would have been frozen into that cache date — the error is what keeps it out, and a test asserts no file is written. Original text: opened by `D-033`'s measurement run. BM-M032 failed with `malformed JSON from SigCom LINCS: EOF while parsing a value at line 1 column 0` — a 200 response with a zero-length body. `D-029` retries transport failures and a fixed status-code list; this is neither, so one empty body costs an entry its run, and the generated-set coverage figure moves for a reason that has nothing to do with the code under test. The question is whether an unparseable body should join the retry set (it is almost certainly transient, but a genuinely malformed payload would then be retried four times for nothing) or whether `FetchError` should gain a variant distinguishing "the host answered with nothing" from "the host answered with something we cannot read" — the latter is our bug, the former is not. The same reasoning as `D-029`'s "a 404 is an answer" applies, in the opposite direction.
- **~~Whether an unmeasured dimension should beat a measured-low one (OQ-12).~~ Resolved 2026-11-05 in `D-047`:** neither, because the question had a false premise — a mean over the scored dimensions is not a quantity two candidates can be compared on, so there was nothing for an unmeasured dimension to beat. The composite is an **interval** over all seven, bounded by what the unscored ones could be, and both bounds divide by the whole weight vector. Measuring a dimension can only narrow it: the floor never falls and the ceiling never rises whatever value returns, so an investigated candidate cannot be punished for having been investigated. An order is a finding only when the higher floor clears the lower ceiling (`RankDecision`), which makes it a partial order — on the CDKL5 anchor, CDKL2's first place is **decided against 24 of 25 rivals and contested by CDKL1 alone**. The three options below were all rejected and none of them is this one. Original text: opened by `D-030`. `composite_score` excludes unscored dimensions from the denominator, which was the right call against fabricating zeros — but it makes a measured-low dimension strictly worse than an unmeasured one. Measured: CDKL2's `knockout_phenotype_overlap` is 0.125 and CDKL1's was never measured, which alone costs CDKL2 0.0835 and the #1 computed-evidence rank (0.5423 vs 0.6258 had it been unmeasured). The rule rewards ignorance about whichever candidate we investigated hardest, and the effect scales with how many dimensions a candidate has measured. Options, none obviously right: score against the full weight vector so unmeasured dimensions cost their weight (punishes sparse data, and most candidates are sparse); report composite alongside `scored_count` and refuse to compare candidates at different counts (honest, weakens ranking); impute a prior per dimension (fabrication by another name, and barred by invariant 5's spirit). **Do not change the weights to make a preferred candidate win** — that is fitting the scorer to a conclusion. Affects every ranking the system produces, so it wants a decision record before any of it is tuned.
- **Effect-size extraction from primary literature (OQ-13).** Opened by `D-031`, and it reopens what `D-021` closed. Slot 2 needs a quantitative effect size with a citation. Engine L retrieves the relation and the PMID but cannot extract the number: **1,194 of 1,242** candidates on the generated set failed Slot 2 with "has N paper(s) but no extracted quantitative fold-change / effect size". `D-021` declared the PaperQA2 sidecar moot because Engine L passed its week-one test — but that test ran against two anchors whose papers a human had already read, so it never exercised extraction. The question is whether to build extraction (a sidecar, or a Rust implementation per `ARCHITECTURE.md` §8's Phase 2 note), and if so how an extracted number earns `Provenance::Primary` without an LLM producing a score — invariant 5 permits a model to *propose a claim by citing a retrieved source*, which an effect size read out of a methods table arguably is, but the boundary needs writing down before any code. Until then the pipeline can only emit where a human has read the paper.
  **Scoped 2026-10-30 (`D-040`), still open.** Deterministic extraction over 21,086 cached PubTator documents: 1,147 quantitative sentences → **73** where the number modifies a phrase that is a gene → **60** after filters. The gene side works and the **agent** side does not — 2 of 10 hand-read are usable, because causal attribution inside a sentence is not a pattern. **Not shipped**, since ~4 of 5 fills would be fabricated. Invariant 5 already permits a model to extract and cite, which is the `sidecar/paperqa/` route `D-021` closed without ever testing extraction. First test case with a known answer: **nabumetone → UTRN 1.2-fold, PMID 22028826**, on BM-M001 whose top Layer 1 target is UTRN. Reproduce: `python3 -I bench/extract/effect_size_ceiling.py`.
  **Measured 2026-10-30 (`D-037`):** unfilled on **449 of 449** eligible candidates in the generated set — and so is Slot 3, so this is not separately binding. Closing it alone moves emissions from 0 to 0.
  **Scoped 2026-10-30 (`D-040`), then half-closed the same day (`D-041`).** `D-040` measured a deterministic parser at "2 of 10" and blamed the method. It was reading the wrong text: `text_hl` is one query-matched sentence, **0** of 21,086 cached records carry an abstract, and the 21,086 are **4,134** distinct papers. **The retrieval half is now built** — `publications/export/biocjson?pmids=…&full=true`, `crates/sources/src/bioc.rs`, `dr pubtator fulltext`, cached by date — and it yields **407** candidate effect statements from 666 papers against 60 from 4,134. **The extraction half is open with a target**: `bench/extract/effect_size_gold.yaml` is 40 hand-read rows, deterministic precision **18/40 (45%)**, and the 22 failures are five flat classes that are all questions about experimental structure rather than about words near a number (agent/measurand swap, another agent owns the number, not an effect size, measurand is not a gene product, agent is a control). Next step is a measured model-extraction run against those 40 rows via the `sidecar/paperqa/` contract — **not** wiring any of this to Slot 2, which at 45% would fabricate the majority of its fills. Reproduce: `python3 -I bench/extract/fetch_fulltext.py .dr-cache <dir>` then `python3 -I bench/extract/fulltext_funnel.py <dir>`.
  **Wired to Slot 2 on 2026-11-06 (`D-048`), and the measurement is owed.** Engine L produced a `MeasuredEffect` only from the two compiled-in anchor papers; every other retrieved paper took a branch returning `None`, which is the `1,194 of 1,242` figure above. `VerifiedReading::to_measured_effect` is the join, `--extract` turns it on, and it is **off by default** so every figure in this repository stays valid. A reading that opposes the route being scored is refused rather than re-signed, and a reading with no stated system is refused at verification because `MeasuredEffect` requires a context and a section label is not a cell line. What is **not** done: `system` and `condition` are new required schema fields, so the whole-request-body cache key misses all 40 of `D-045`'s readings and **re-measuring the route under this contract costs ~$0.61 and needs a credential this environment does not have.** So the route now reaches the slot and its precision under the current prompt is unmeasured — `D-045`'s 64.3%/92.9% describes the pre-`D-048` prompt. **Measured 2026-11-06 (`D-053`).** 40 of 40 rows, `claude-opus-5-5` at effort `high`: **0 false positives on 22 of 22 wrong rows for the second independent run**, measurand 100%, precision **54.5% against the hand-read row and 81.8% as a true reading**, recall 33.3% exact / 50.0% truthful. Precision fell from `D-045`'s 64.3%/92.9% because proposed volume dropped 14 to 11, not because anything became wrong — the three lost rows (12, 13, 37) are declined solely for stating no system, which is `D-048`'s new rule 7 working. **Recall is a floor, not a rate**, because the gold set records no system and so scores a correct refusal as a miss (`OQ-23`). Row 21 picked the superseded n=3 value in both runs, which promotes it from noise to a named failure mode. Note throughout that this still moves emissions from 0 to 0 while Slot 3 blocks all 449 (`D-037`).
  **Prerequisite built 2026-10-30 (`D-043`).** `Measurand` is a required argument of `MeasuredEffect::new`, `Unspecified` cannot fill Slot 2, and a reading about something that is not the gene's product is a construction error. **This moves the bar a model route must clear from 45% to 80%**: over the 10 of 40 gold rows where the deterministic route states an eligible measurand, 8 are usable, so the honest comparison for an extractor that states its measurand is 80%, not the 45% it scores over everything it proposes. It blocks 10 usable readings for not saying what they measured — the trade is a quarter of the volume for nearly double the precision, which is the right direction for a gate a clinician may act on. **Neither benchmark moved** (anchors byte-identical; generated-set report byte-identical, since Slot 2 was already unfilled on 449 of 449). The extraction half remains blocked in this environment: no `ANTHROPIC_API_KEY`, no `anthropic` package, `sidecar/` not yet created.
- **A tissue-matched signature source for brain and skeletal muscle (OQ-14).** Opened by `D-031`, and the binding constraint on emission. Slot 3 blocked **1,242 of 1,242** candidates — every one, in all 11 entries that reached it. `D-017`'s strict withholding of cancer-cell-line-only evidence is correct and is not the thing to relax; ~~the gap is that L1000's panel has no brain or skeletal-muscle line, so Engine S can never satisfy Slot 3 for a neurological or muscular disease.~~ **Withdrawn 2026-11-06 by `D-059`:** L1000 profiles iPSC-derived neurons, neural progenitors and primary skeletal muscle, for at least 200, 424 and 386 US-approved drugs, and Engine S has never requested those cell lines. The cache counts this sentence rested on measured our retrieval, not the dataset. **Retrieval half decided 2026-11-06 (`D-060`):** Engine S now ranks within neuron and muscle cell lines for brain and muscle cases. Measured: 8 eligible candidates fill Slot 3 for the first time, every one on a hit with FDR 0.48–0.89 (`OQ-27`). **Under `D-062`'s replication rule none of the 8 replicates** (measured 2026-11-07); under the reviewed rule (2026-11-08) no candidate fills Slot 3 from L1000 at all. The anchors escape only via the Rarebase NGN2 neuron screen. Candidates: more direct screens in the relevant cell type (same ask as `OQ-9`, and they would share an assay), or a defensible tiered admission of cancer-line evidence at a tagged lower confidence — which `D-017` explicitly made conditional on `OQ-1`-style calibration and `D-024` did **not** supply, since Tahoe showed expression, not directional predictiveness. **Do not relax Slot 3 to make the benchmark emit.** **One precondition was removed 2026-10-24 in `D-032`**: before that date the Slot 3 comparison could not match *any* cached LINCS signature for *any* case in the set, because GTEx and UBERON share no spelling and the rule was a substring test — 0 of 156. So the 1,242/1,242 figure above is a true count of what the gate did and an unreliable guide to what the gate *would* do with a working comparison. **Re-measured 2026-10-24 by controlled A/B**: with a working comparison, 3 of 16 entries emit and abstention drops to 81.2%, so Slot 3 was blocking far more than the evidence warranted. But the three candidates that came through fail `D-033` and `D-034` — a rank-artifact effect size and no drug identity — so the gap this question names is **not** closed, and the figure to watch is no longer the Slot 3 count alone. **Re-measured again 2026-10-29** after both gates were fixed: abstention is back to 100% and emissions to 0, with Slot 2 now correctly unfilled for every Engine S candidate (`D-033`). So this question is wide open and its own figure has grown — the Slot 2 count was previously understated because Engine S candidates "had" a number. Note also that the per-slot breakdown this question quotes **undercounts Slot 4 entirely** (`D-035`). **Decided in part 2026-11-06 (`D-058`):** the second candidate above, tiered admission of cancer-line evidence, is chosen, at a weight that must be measured before anything counts (`OQ-26`). Direct screens in the relevant cell type remain the better answer wherever they exist. **Tiered admission built 2026-11-14 (`D-067`):** a tumour-line hit on a landmark gene in its signature's extreme 5% fills Slot 3 at `D-063`'s weight, only under a `--transfer-threshold` the run sets, and none is set by default. Measured on the generated set: 2 of 46 tumour-line hits carry a weight, 1 of them on an approved drug, and emissions stay at 0 under every threshold while Slot 2 blocks all 507 eligible candidates.
  **Scoped 2026-10-30 (`D-040`), still open, and confirmed as a data-acquisition project.** Measured over 477 cached SigCom LINCS files: **skeletal muscle 0 signature records** — absent, not scarce — and brain/CNS **19 records across 4 perturbations, of which 1 is a named compound** (`dehydrocholate`). The cached panel is a cancer-cell-line panel and the two tissues this project is built around are the two it has least of. No parser or gate change reaches it; `OQ-9`'s non-fitness assay in a disease-relevant cell model is what would settle it. **Slot 3 is right and the evidence is missing** — do not relax it. Reproduce: `python3 -I bench/extract/tissue_signature_ceiling.py`.
  **Measured 2026-10-30 (`D-037`):** unfilled on **449 of 449** eligible candidates — the same 449 that `OQ-13` blocks. The phrase "the binding constraint on emission" above is withdrawn: Slot 2 and Slot 3 are **jointly** binding on every eligible candidate, and neither one alone is the constraint. The eligible-population tally was built to choose between these two and it says the choice is false.
- **The gold set cannot score the system axis, so extraction recall is a floor (OQ-23).** Opened 2026-11-06 by `D-053`. `D-048` made `system` a required field and the route now declines a magnitude whose article never names the system it was measured in — rows 12, 13 and 37, which is the whole of its measured cost. Those refusals are correct: `MeasuredEffect::context` is required and non-empty, so there is nothing honest to put there. But `bench/extract/effect_size_gold.yaml`'s `verdict: usable` is the **quadruple** (agent, gene, magnitude, direction) and records no system, so it counts a correct refusal as a miss and **33.3%/50.0% recall is a floor rather than a rate**. The fix is the one `D-045` already made for the condition axis: a hand-verified `system` per row, plus a scoring outcome for "declined because the article states none" that is counted apart from a miss. Needs a human to re-read 40 passages, which is why it is a question and not a commit. Until then, quote precision from this gold set and treat recall as bounded below.
- **A hand-read figure gold set (OQ-30).** Opened 2026-11-14 by `D-068`. Figure readings fill nothing until `bench/extract/figure_gold.yaml` holds rows a person read and `dr extract figures --write-trust` scores them. Each row is one panel: PMID, BioC figure id, compound and MeSH id, gene, verdict, and for a usable row the panel, a fold band, direction and measurand, plus `read_by` and `read_on`. It needs not-usable panels as well as usable ones, because a set with none cannot catch a false positive. It also needs a team decision on the bar (`--figure-bar`, `--figure-min-proposed`), which is `D-058` step 5 and has no default.
- **~~How a Lead is ranked, reported and audited (OQ-34).~~ Closed as moot 2026-11-19, the same day it opened,** by `D-073`'s probe: both arms fail, so there is no Lead tier to report. Reopen only if `D-073` reverses. Original text: opened 2026-11-19 by `D-073`, and **deliberately not designed there**. A Lead is the lower tier: a direction with at least two independent sources, Slot 4 passed, magnitude stated unknown. What is undecided is everything about presenting one. A Lead has no effect size, so `point_estimate()` cannot order a list of them and `Confidence` means nothing — ranking by source count rewards whichever source happens to be largest, which is `D-019`'s population error waiting to be made a seventh time. Nor is it decided whether a Lead travels in the same report as a `Candidate` (one list with a tier column, where a reader's eye will not hold the distinction) or in a separate section (two reports to keep in sync, which is how `D-035` happened). Nor what a Lead's own failure states are: a direction with one source is not a Lead, and `D-023` says that is distinct from a direction with two that disagree. **It must not be designed before `D-073`'s probe returns** — if the probe fails both arms there is no tier to report, and a built reporting surface would then be pressure to ship it anyway. If the probe passes, the first question to answer is the ordering one, because it is the only one that can manufacture a ranking out of nothing.
- **~~Whether a cytotoxic drug may reach a screen shortlist for a child's quality-of-life case (OQ-35).~~ Resolved 2026-11-19 in `D-075`** — without a rule: proportionality does not enter Slot 4 (a drug-class list is the shape `D-039` measured dead twice, and an ATC- or indication-derived signal needs a source this repository does not hold), the judgement stays with the clinician where `D-001` already puts it, and the output states what a passing Slot 4 did and did not ask. **It reopens when such a drug reaches emission, and nothing in this system can detect that** — `vinorelbine` carries the same `RegulatoryStatus` as allopurinol. Original text: Opened 2026-11-19 by `D-074`, which made the question visible rather than creating it. On the CDKL5 anchor the two approved drugs blocked only by what the proposed screen would measure are `aminolevulinic-acid`, a photosensitiser for glioma surgery, and `vinorelbine`, a vinca-alkaloid chemotherapeutic — and **both cleared Slot 4**, correctly by the rule Slot 4 has: it asks whether the label warns about the phenotype being treated (`D-039`), and neither label warns about seizures in the sections that block. Slot 4 has never asked whether a drug's own risk is proportionate to a quality-of-life indication, and `RiskTier` is set from hazard matches rather than from what kind of drug it is. Three things are undecided and only the team can decide them: whether proportionality belongs in Slot 4 at all or in the report a clinician reads (`D-001` says every output reaches a family only through a clinician); whether a rule would be a drug-class list, which invariant 6 and invariant 7 both argue against, or an ATC/indication-derived signal, which needs a source this repository does not hold; and whether a screen shortlist is even the right place to enforce it, since proposing a cytotoxic for a *screen in a dish* is not proposing it for a patient. Do not add a keyword list for this; that is the shape `D-039` measured dead twice. Until it is decided the output states the drug and its approval pathway and leaves the judgement with the reader.
- **~~Whether the withheld list and the abstention tally count rows or compounds (OQ-36).~~ Resolved 2026-11-20 in `D-078`** — both, named: `considered` and `eligible` count records, `considered_compounds` and `eligible_compounds` count drugs by `CompoundRef::identity_key()`, and the report line says which is which. Measured on the same UTC cache date as `D-077`'s A/B: **2,111 records over 2,030 drugs considered, 530 records over 500 drugs eligible** (+4.0% and +6.0%), every scored figure and the whole screen block unchanged, and Slot 2 and Slot 3 still blocking 100% of the eligible population under either count. Original text: Opened 2026-11-20 by `D-077`, which made it visible at a size worth deciding. A `WithheldCandidate` is one *record*, not one drug: a compound reaching a target through two engines has always produced two, and on the ADSS1 anchor the 23 Engine P records are **16 distinct compounds**, the seven duplicates each being one drug reached through both IMPDH1 and IMPDH2 — paralogs for which Open Targets lists the same inhibitors. The abstention tally counts records, so `considered` double-counts them, which is `D-019`'s population error in a new place. Three options and none is free: merge the records and lose one of the two pathway nodes; carry every route on one record, which changes the report's shape and every reader of `withheld_candidates`; or keep records and report the distinct count beside them, which is the cheapest and leaves two numbers a reader must not confuse. Whichever is chosen, the figures already published are **records** — say so when quoting them.
- **Whether a curated counter-evidence audit may be recognised by a compound's name (OQ-37).** Opened 2026-11-20 by `D-077`, which deleted one name test and then measured the one behind it. `crates/layer3/src/counter_evidence.rs` reaches its three curated audits through `comp_upper.contains("OXYPURINOL")`, `contains("ALLOPURINOL") && sym == "CDKL2"` and `contains("METFORMIN") && sym == "ADSS2"` — substring tests on a name, which is invariant 7's banned shape and looser than the equality test `D-077` removed. The measured consequence: **27 of the 28 records that removing the allowlist added carry zero items**, so the widening bought the trace and not the audit. What would fix it is the shape this repository already uses for an external table: audits keyed by `(CompoundAccession, gene accession)`, loaded from a path like `--ema` and `--redundancy`, with a state separating "no audit table loaded" from "no audit for this pair" (`EmaLookup`'s rule, `D-056`) so a silence is a claim about the table rather than about the pair. Two things make it a question rather than a commit: the table does not exist, and the four audits that would populate it are hand-written prose with provenance that `OQ-24` is already re-reading. Do not widen the substring tests in the meantime; that is `D-039`'s measured-dead shape.
- **Our own query strips a drug's salt, and then we read its identity off another product's label (OQ-38).** Opened 2026-11-20 by `D-078` and re-grounded the same day by the review of it, which found the cause one layer up from where the record first put it. `openfda::normalize_drug_name` strips a hand-written suffix list (` HYDROCHLORIDE`, ` HCL`, ` SODIUM`, ` POTASSIUM`, ` SULFATE`, ` MALEATE`) and `urls::label_by_generic_name` normalises **before** building the URL, so `MYCOPHENOLATE SODIUM` asks openFDA for `MYCOPHENOLATE` and gets mycophenolate mofetil. **openFDA answered the question we asked.** Measured: `MYCOPHENOLATE SODIUM` and `MYCOPHENOLATE MOFETIL HYDROCHLORIDE` both carry UNII `9242ECW6R0`, `ALLOPURINOL SODIUM` carries `63CZ7GJN5I`, and **65 of the 483 openFDA responses that returned a label on 2026-11-20 name a product whose suffix the normaliser strips** — 13.5%, not a rare path. Four consequences, of which `D-078` addressed only the first: (a) a drug count keyed on the accession merges separate products, worked around by trusting an accession only when the label's name agrees; (b) **Slot 4's hazard scan reads the base product's label sections**, so a salt's own warnings are never seen; (c) the cache key is the normalised URL, so invariant 4 records one `(source, query, date)` for two compounds and cannot tell them apart; (d) the evidence store writes `compound_accession` with no discrepancy marker and looks up by it, so `dr store compound 9242ECW6R0` returns two products' rows as one drug's evidence months later. **The emission consequence is the one that matters:** an emitted candidate can carry another product's accession and that product's approval, which is invariant 7 answering about the wrong substance — unbitten only because Slots 2 and 3 block every eligible candidate, the masking `D-034` records. The leading option is a seventh `RegulatoryStatus` state produced in `OpenFdaLabel::regulatory_status`, which already takes `queried_as` and already has `AmbiguousCombination` as the sibling claim whose doc says asserting `unii[0]` there would be "a guess dressed as an accession"; the alternatives are querying without stripping (costs coverage where the base label is the right answer) or keeping the identity and marking the candidate. Whichever is chosen, `identity_key()`'s workaround should then collapse to "accession, else name", and the key should say which rule produced it the way `GeneMatch` does for genes. **Until then: `name_differs_from_label()` is the only thing that records the discrepancy and `identity_key()` is its only reader, so check it before quoting any identity off a label.**
- **Where the seven designed dimension weights come from (OQ-33).** Opened 2026-11-17 by the review of `D-072`. `crates/rank/src/weights.rs`'s `DESIGNED` — 0.20, 0.10, 0.15, 0.20, 0.10, 0.15, 0.10 — is the scale every composite figure in this repository is a share of, and **nothing derives it**. `ARCHITECTURE.md` §3.1b argues for the seven *dimensions* and states no weight; no decision record states one either; `WeightVector::try_new` checks a `Designed` basis against the constant in its own file, so the check is real and its reference is not independent. By `D-057`'s own rule these constants are unsourced. That is not a reason to change them — changing one invalidates `D-030`, `D-044` and `D-047` together — it is a reason to write down the argument for them, or to record that there is none and that they are a starting point nobody has revisited. Until then "designed" means hand-set and never re-derived, and the printed label says so. Note the ordering constraint: the derivation cannot honestly be fitted, because `D-072` measures that the labeled set cannot fit a vector, so this is a human writing down reasoning, not a run.
- **Who may read an evidence store, and what may leave this machine (OQ-32).** Opened 2026-11-16 by `D-072`, which built the instrument and deliberately not the control. `dr store disclosure` reports what a store holds about a patient -- for `cases/cdkl5_n1.yaml`, nine HPO accessions, seven failed antiepileptics, sex, age at onset and the variant, all of it inside the recorded report. What is undecided is everything after that: whether a store may be shared at all, with whom, and whether a shareable form (de-identified, or candidates-only with no `report_json`) should exist. It is not buildable from here. `D-001` scopes this to an internal tool with no review workflow and no access control and says that reverses when the Foundation work needs one; `OQ-3` already says to ask the Foundation for the gene list before any patient data. **So the next move is a question to them, not a commit**: what will they be sent, and what must not travel with it. Building to a guessed answer is the product `CLAUDE.md` forbids, and a redaction that nobody specified is worse than none, because it reads as a guarantee.
- **~~Layer 3 audits Engine P comparators from a two-name allowlist (OQ-31).~~ Resolved 2026-11-20 in `D-077`** — every comparator is audited, measured by a controlled A/B on one UTC cache date: no metric moves, the eligible population grows 481 → 530 with Slot 2 and Slot 3 still blocking 100% of it, the cost is +240 requests all of which are cache hits, and the blinded CDKL5 run now carries `ALLOPURINOL` against XDH as a withheld record — resolved, Slot 4 passed, blocked by Slots 2 and 3 — where the report previously held no record of it. 27 of the 28 new records carry **zero** counter-evidence items, because the audit still reads only the four hand-written ones (`OQ-28`). Original text: Opened 2026-11-16 by `D-071`. `crates/layer3/src/lib.rs:690` runs the counter-evidence audit on an Engine P pathway compound only when its name is `OXYPURINOL` or `D-RIBOSE`. Every other Engine P candidate — including **allopurinol itself**, which the blinded run surfaces against XDH — is skipped before any evidence is read, so its absence from the withheld list is a property of the allowlist and not of the evidence. Two things are wrong with it: a compound recognised by its name is the shape invariant 7 bans, and an unrun check that leaves no trace is `D-020`'s rule. It has been harmless because the curated arm emits allopurinol through the paralog route instead, which is exactly the masking pattern this project has hit before. Options: audit every Engine P comparator; audit those whose pathway node is a case target; or keep a list and make the skip visible in the report. Any of them moves Layer 3's output, so it needs a controlled A/B on an unchanged cache (`D-032`) and a re-measurement of `D-071`'s blinded claim.
- **What provenance tier a preprint or accepted manuscript should carry (OQ-29).** Opened 2026-11-08 by `D-064`. A free-copy reading keeps `Provenance::Primary`, with the copy's version (published, accepted manuscript, submitted preprint) in the locus, so a preprint is scored at the published paper's tier. Options: a separate tier below `Primary` for unrefereed versions; admitting only published and accepted versions; or keeping `Primary` and reporting the version. Moot while `--free-copies` is off by default and added no pair sentence on the 8 pairs measured; it binds the day a free-copy reading fills Slot 2.
- **~~When opposing literature should count as a contradiction (OQ-28).~~ Decided 2026-11-07 by the human, implemented in `D-062`:** **majority rules.** Opposing publications block only when they outnumber supporting ones, summed per compound from PubTator's relation counts; a mixed record is reported as `WeakensMechanisticClaim` and does not block. A contradiction is Slot 2's own failure, `SlotFailure::ContradictedByLiterature`, and the tally prints the contradicted count. A relation PubTator returns under two of a gene's symbols counts once. Measured 2026-11-08: 143 of 479 eligible candidates contradicted (`D-062`). Original text: opened 2026-11-06 by `D-061`. Now that counter-evidence reads PubTator, any single opposing relation blocks Slot 2: 909 of 1,989 candidates (45.7%) and 253 of 479 eligible ones are contradicted, 908 of them Engine L candidates whose pair PubTator indexes in **both** directions, 290 on one opposing publication. Options: opposing publications must outnumber supporting ones; a minimum opposing count; contradiction only within the case's tissue; or demote a mixed-direction pair to a reported `WeakensMechanisticClaim` rather than a block. Second half: the per-slot tally reports a contradicted candidate as "Slot 2 unfilled", so a contradiction is invisible in the summary (`D-035`'s gap). Both are moot while Slot 2 is unfilled everywhere, and both bind the day it is not. **Decide the rule before `OQ-13` or `OQ-27` lets Slot 2 fill.**
- **~~What statistical support a signature hit needs before it fills Slot 3 (OQ-27).~~ Decided 2026-11-07 by the human, implemented in `D-062`:** **the gene's rank within each signature.** Built as a replication test: a drug's signatures in the target tissue are counted for the gene in its own most extreme 5% across that tissue's signatures in the route's direction, an exact binomial tail per drug at the gene's actual tail rate, Benjamini–Hochberg across every drug profiled there, replicated at q ≤ 0.05. `D-060`'s FDR was the wrong statistic (a single gene's p cannot fall below about 0.083, so its FDR cannot reach 0.05), not evidence of noise. Measured 2026-11-08: eligible Slot 3 fills 8 → 0, so no drug replicates on any target in the generated set (`D-062`). Original text: opened 2026-11-06 by `D-060`. Engine S fills Slot 3 from any SigCom hit in the right direction and the right tissue, with no significance threshold. The 8 eligible candidates that `D-060`'s tissue-matched retrieval brought to Slot 3 for the first time all carry FDR 0.48–0.89, at z-scores in the saturation band `D-033` measured. Harmless while Slot 2 blocks everything, and an emission built on noise the day it does not. Options: an FDR ceiling on the rank hit; requiring agreement across more than one signature (dose, time or cell line); or reading the per-signature characteristic-direction value `D-059` found and requiring a minimum rank of the gene within that signature. A threshold is a policy choice about acceptable risk, so it wants deciding, not tuning to the benchmark. **Do not choose it by what makes the generated set emit.**
- **A calibration dataset for evidence transferred between tissues (OQ-26).** Opened 2026-11-06 by `D-058`, and the first step on its critical path. A tissue weight has to be measured: the same compounds and genes, profiled in a cancer line and in neurons or skeletal muscle, scored by how often the direction agrees. Candidates, in order of value: (1) **the Rarebase NGN2 screen in full**: many FDA-approved compounds already profiled by RNA-seq in glutamatergic neurons, the screen the CDKL5 anchor rests on, and the only such dataset the project has a relationship with; (2) **L1000's full release**, which has some neural cell types, though our cache holds only 19 brain/CNS signature records naming 1 compound, so overlap with cancer-line compounds is unmeasured; (3) **literature pairs** reporting one compound on one gene in two systems, which the extraction route can now find. Not yet known: whether any of these overlaps enough compounds to estimate a weight at all. If none does, the honest result is no weight, and `D-058` reverses. **Feasibility answered the same day by `D-059`: candidate (2) suffices.** L1000 has 2,260 neuron, 3,265 neural-progenitor and 2,569 skeletal-muscle compounds paired with a tumour-line profile at the same dose and time, at least 179, 404 and 386 of them US-approved, and its per-signature files are fetchable per query. Still open: the weight itself, which needs those files read. **Answered 2026-11-07 by `D-063`:** same-side agreement above an empirical null is w = +0.020 (neurons), +0.035 (progenitors), +0.039 (myoblasts), +0.035 (muscle), every interval above zero, about a third to three quarters of tumour-to-tumour agreement. Requiring a second tumour line to agree raises w two to three times. How the weight enters Slot 3 is `D-058` step 5 and still the team's to set.
- **A regulator for drugs approved in neither the US nor the EU (OQ-25).** Opened 2026-11-06 by `D-056`, which closed `OQ-18` without reaching its own worked case. **Imeglimin is approved in Japan, was never filed through EMA's centralised procedure, and is therefore still `Unresolved`** — while carrying a curated Slot 2 effect on ADSS2 (`D-055`), so it is a compound this project has a measurement for and cannot emit. PMDA is the register that would resolve it. Two things make this more than a one-off: PMDA publishes no open English API that we have checked, and the `NonUsJurisdiction` enum deliberately has one variant, so adding Japan is a variant plus a reader and not a redesign. Note also what EMA does **not** reach: nationally authorised generics are absent from the centralised register, so metformin appears only in combinations and nabumetone not at all — a non-US generic is a second, larger gap than Japan.
- **The three built-in anchor measurements: two are unsourced and one is unpublished (OQ-24).** Opened 2026-11-06 by `D-055` as an auditability question and **widened the same day by `D-057`**, which traced all three by hand through `data/`. Metformin → ADSS2 at 1.80x (PMID 36058289) and imeglimin → ADSS2 at 1.68x (PMID 40638403) are **absent from every document this repository holds and from every text the pipeline can retrieve**: the ADSS1 summary names the metformin paper and the antibody check but states no magnitude, and imeglimin appears in no file in `data/` at all. `D-055`'s "a human plainly did read the full paper" is withdrawn — that rested on the antibody detail, which is in our own summary document rather than in the paper. The metformin row carries the ADSS1 anchor's emission; the imeglimin row carries nothing, since invariant 7 rejects the compound (`OQ-25`). **What closes it: one human pass over the two PDFs recording, per number, the figure panel and the experimental condition — or deleting the number.** That also closes `D-048`'s two `Unstated` conditions, since they are the same two measurements. `OQ-13` cannot: extraction reads retrieved text and for these two PMIDs there is none. **The third row is a separate ask.** Allopurinol → CDKL2 at 2.53x traces cleanly to `data/Edited Potential N=1 …pdf`'s Figure 1 caption, so it is internally sourced and **externally unverifiable** — the Rarebase screen is unpublished and its data unreleased, so nobody outside that collaboration can check the measurement the CDKL5 anchor's whole result rests on. That needs the collaborator to publish or release, not a human pass. Until then, quote `--no-curated` (`recall @1 0.0%`) as what the system can establish and the 50.0% arm as a pipeline plus three hand-entered constants. **Add to the human pass (`D-062`):** the metformin → ADSS2 informational audit in `crates/layer3/src/counter_evidence.rs` reads "1.80-fold mRNA/protein ... in healthy rat gastrocnemius" with provenance "Cheng et al. 2022 Fig 3". The figure attribution is as unsourced as the number, so confirm both against the paper or delete both. **`D-064` checked the free-copy route on 2026-11-07:** Unpaywall reports both papers closed.
- **~~Ten requests a run fail non-retryably and the instrument cannot name them (OQ-22).~~ Resolved 2026-11-06 in `D-054`:** **nine of the question's own words were wrong — they did not fail.** All ten are 404s from AlphaFold, five each on BM-M001 (DMD) and BM-M007 (RYR1), and `D-029` had already decided that a 404 is an answer. `FailureKind` now has four states split by who owns the fix, `TrafficCounts::absent` counts answers apart from failures, and `FailedRequest` keeps the source and URL so this never needs a second run to chase. The real cost is elsewhere and is permanent: `P21817` (RYR1, 5,038 aa) has no AlphaFold model, so dimension 2 cannot be computed for the RYR paralogs and their composite intervals carry 0.10 of **unscorable** weight (`D-047`) — not missing data, a structure that does not exist. Original text: opened 2026-11-06 by `D-052`'s counter on its first real run, which reported `10 live, 10 failed` with no way to say which source or which query; BM-M007 finished in 0.3s, ruling out a retried transport failure and correctly pointing at a first-attempt outcome.
- **~~Runtime observability (OQ-21).~~ Resolved 2026-11-06: `D-052` shipped the counters, `D-054` decided the framework half as *no framework*.** Three questions have ever been asked of this output — is the run hung, how much of it was live, and what failed — and all three are answered by typed records on the instrument (`TrafficCounts`, `FailureLog`) printed to stderr, leaving every report byte-identical. A span tree would have recorded all three and surfaced none, because nothing consumes it: `D-051`'s finding was that the missing thing was never a framework but a reader. Reopen when a consumer appears that is not a human reading stderr — a CI gate or a dashboard — at which point a schema and a stream earn their dependency.
- **Demonstrating a differentiating result against MATRIX (OQ-5).** Still zero. The generated set widens the search but does not by itself produce one: its positives are curated *indications*, mostly symptomatic therapies, which `D-007` assigns to the formulary baseline rather than to the paralog route. A differentiating pair needs a disease where a paralog-compensation answer exists *and* MATRIX ranks it poorly. Whether such pairs exist in quantity is an empirical question the generated set is the instrument for, not a thing the harness can be made to report.
