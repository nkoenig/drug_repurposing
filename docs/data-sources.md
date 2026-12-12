# External data sources

Access status as verified on 2026-10-09 unless noted. "Verified" means a call actually succeeded, not that documentation claims it works. Record a query date with every retrieval; several of these change under you.

## Layer 1 — target selection

| Source | Used for | Access | Status |
|---|---|---|---|
| Ensembl Compara | paralog candidates | REST, open | not yet exercised |
| HGNC | gene families, **symbol history** | REST, open | not yet exercised |
| PANTHER | gene families | REST, open | not yet exercised |
| UniProt | canonical accessions, domains | REST, open | not yet exercised |
| InterPro / Pfam | domain composition | REST, open | not yet exercised |
| AlphaFold DB + Foldseek | structural similarity | bulk + local binary | binary, not vendored |
| GTEx | expression (real TPM, not categorical labels) | REST/bulk, open | **v0.1 substituted HPA categorical labels here — do not repeat** |
| Human Protein Atlas | expression | REST, open | categorical only; not a substitute for GTEx |
| Allen Brain Atlas | CNS expression windows | API, open | not yet exercised |
| MGI / IMPC | knockout phenotypes | REST/bulk, open | not yet exercised |
| DepMap | paralog dependency | bulk, registration | not yet exercised. Single-knockout: any pair-level buffering derived from it is **inferred**, never a measured double knockout (`D-022`) |
| Dede 2020 enCas12a paralog screen (secondary) | **functional redundancy** (dimension 7), 403 pairs × 3 cancer lines, zdLFC | `static-content.springer.com` Additional file 3 | **loaded 2026-10-22** (`D-022`). `PMID:33059726`, CC BY. SL threshold zdLFC < −3, 24 pairs qualify. **Neither anchor pair is in it.** PMC serves an interstitial, not the file — use the Springer host |
| AbbVie 36K paralog enCas12a screen | **functional redundancy** (dimension 7) at genome scale, 35,108 pairs | bioRxiv `10.1101/2024.07.16.603642` supplementary zip, 59 MB | **loaded 2026-10-22** (`D-023`). Flister et al. 2024. Table S2 = NCI-H1299 with expression; Table S5 = ~20 lines without. **Both anchor pairs present.** `curl` is blocked; the link resolves in a browser. Extract with `bench/extract/paralog_redundancy_flister2024.py` |
| UCD paralog-buffering / protein-compensation sets | redundancy, protein level | web download | De Kegel/Ryan; Venkatesh 2024 |
| Open Targets safety liabilities | upregulation ceiling | bulk Parquet / MCP server | curated from ToxCast, AOP-Wiki, literature |

**No knowledge graph has paralog edges.** Monarch has orthologs only; PrimeKG, RTX-KG2 and ROBOKOP have neither. This layer is ours to build.

## Layer 2 — target to compound

### Literature (Engine L)

| Source | Why it matters | Access |
|---|---|---|
| **PubTator 3** | relations are *typed and directional* — STIMULATE, INHIBIT, POSITIVE_CORRELATE, NEGATIVE_CORRELATE, CAUSE, TREAT. The only free resource where directional chemical→gene expression claims are pre-extracted. >1B annotations, weekly refresh | REST + bulk FTP, open |
| Europe PMC annotations | sentence-level evidence | REST, open, no auth |
| **Europe PMC search** | every paper naming a gene or disease, with PMCID, open-access flag and abstract. `resultType=core`, `cursorMark` paging, 200 a page, about 30 s a page. Used by the literature survey (`D-083`) | REST, open, no auth |
| **PMC open-access store** | each open-access article as a folder: JATS XML, metadata (licence, retraction), figure images, supplementary files. `https://pmc-oa-opendata.s3.amazonaws.com/?list-type=2&prefix=PMC<id>.` lists it. PMC's own pages and Europe PMC's file links refuse programs; this does not. Holds only open-access papers (`D-083`) | S3 over HTTPS, open, no auth |
| LitSense | finds the single supporting sentence | REST + `pylitsense` |
| PaperQA2 | citations bound to passages; Crossref/Semantic Scholar/Unpaywall metadata including **retraction checks** | Python, Apache 2.0 — sidecar only |

### Measured signature (Engine S)

| **AlphaFold DB** | predicted protein structures, for paralog dimension 2 | EBI, open |

**AlphaFold, verified 2026-10-23.** Structures fetch cleanly for all four anchor proteins — CDKL5 `O76039`, CDKL2 `Q92772`, ADSS1 `Q8N142`, ADSS2 `P30520` (accessions checked against `rest.uniprot.org`; note `P51608` is **MECP2**, not CDKL5, and is easy to reach for by mistake). Two gotchas, both of which produce an HTML body where mmCIF is expected:

- **Do not build the file URL from a pinned model version.** `AF-{acc}-F1-model_v4.cif` now returns **HTTP 403** — AlphaFold DB is on **v6** and retired the old paths. Resolve through `/api/prediction/{accession}`, which returns the current `cifUrl` and `latestVersion`; both go into the provenance.
- **The file host rejects clients whose User-Agent looks like curl.** A request with no UA, or `curl/8.0 ...`, gets 403; the project's own `dr-sources/<version>` gets 200. Nothing needs changing in the Rust client — but a `curl` reproduction from the shell will fail misleadingly unless `-A` is passed.

`alphafold::looks_like_mmcif` exists for exactly these: without it a 403 page reaches Foldseek and fails several steps later as an opaque parse error.

**Foldseek is not installed in this environment.** Dimension 2 therefore reports `Unscored` with the reason, and `dr --structures` warns. It is an external binary by design (`CLAUDE.md`); install from `https://github.com/steineggerlab/foldseek`.

**L1000 measurement tiers.** Three, not two. `pr_is_lm=1` marks the 978 directly measured landmarks; `pr_is_bing=1` marks the larger "best inferred" set the Broad considers well supported; neither flag set means the value is weakly imputed. Both columns live in `GSE92742_Broad_LINCS_gene_info.txt.gz` on GEO. `tahoe_check/landmark_check.sh` reads them. **Resolved 2026-10-17:** CDKL2 `lm=0,bing=1`; ADSS2 `lm=0,bing=1` (filed under pre-2021 symbol `ADSS`, gene 159); XDH `lm=0,bing=1`; CDKL5 `lm=0,bing=0`. 978/12,328 landmarks, parse verified. `ADSSL1`/`ADSS1` absent from the L1000 gene space.

**L1000 level 3, the only fold change L1000 holds** (`D-066`, 2026-11-08):
- **Files.** `s3.amazonaws.com/macchiato.clue.io/builds/LINCS2020/` serves `level3/level3_beta_trt_cp_n1805898x12328.gctx` (89 GB, float32) and `level3/level3_beta_ctl_n188708x12328.gctx` (18.6 GB, float64). The bucket refuses listing but serves these paths and honours byte ranges.
- **Layout.** Both files are uncompressed HDF5 with a contiguous `0/DATA/0/matrix` of one row per sample, data offsets 6144 and 6003. Each plate's samples are adjacent, so a plate is one range request.
- **Metadata.** `instinfo_beta.txt` (675 MB) is the only file mapping a well to compound, dose, time, vehicle status and `qc_pass`.
- **Gene symbols.** `geneinfo_beta.txt` uses `feature_space` values `landmark`, `best inferred` and `inferred`, and still files ADSS2 as `ADSS`.
- **QC.** Only 10.0% of neuron (NEU) compound wells pass Broad's QC.

| Source | Query shape | Access |
|---|---|---|
| SigCom LINCS | accepts a single gene; returns mimickers and reversers | REST, documented API |
| Drug Gene Budger | single-gene up/down regulators — its entire function | web + API |
| L2S2 | 33,621 compounds, 7,508 CRISPR KOs, 248 lines | web; no documented API |
| **Tahoe-100M** | measured full-transcriptome scRNA-seq | HuggingFace, open |
| RummaGEO | gene sets computed from GEO studies | S3 bulk; metadata (16,858,293 B) and GMT (536,171,815 B) **both fetched 2026-11-19, to session scratch and NOT to a dated cache key** |
| PharmOmics | drug signatures across tissues and species | **NOT RETRIEVABLE 2026-11-19**: server 401s every path |
| ChemPert | curated perturbation signatures, incl. non-cancer cell types | web download; **never fetched, and excluded from `D-073`'s probe** |
| CTD chem-gene | literature-curated chemical→gene direction | `ctdbase.org` bulk TSV, 41 MiB; **fetched 2026-11-19** |
| CREEDS | curated + automated GEO drug perturbations | `maayanlab.cloud` JSON, two files, 17 MiB + 83 MiB; **both fetched 2026-11-19** |
| EBI Expression Atlas | curated differential experiments with factors | `ebi.ac.uk/gxa` JSON + FTP; **fetched 2026-11-19** |

**Two identifier and sign traps, each measured, each of which alone produces a false negative** (`D-073`'s probe, 2026-11-19). Both were caught by reading a funnel rather than a total, which is the only reason either is written here instead of sitting inside a published number.

- **RummaGEO's `up` is higher in the SECOND group.** A set named `GSE123-4-vs-7-human up` holds genes higher in group **7**, not group 4. Established by positive control, not by reading the docs: across every glucocorticoid-versus-control comparison in the human release, the canonical induced genes `FKBP5`, `TSC22D3`, `PER1`, `KLF15`, `DDIT4` and `ZBTB16` landed on this reading **645 times against 34**. The naive reading inverts every claim, so a probe built on it measures **anti**-agreement and reports a rate below chance — which reads like a finding about the world and is a finding about a convention. Set names also carry comma-joined accessions (`GSE211354,GSE211355-4-vs-7-human up`); the group indices belong to the **first** accession, which is how the metadata keys them.
- **LINCS level-5 column ids carry a batch suffix that `compoundinfo_beta.txt` does not.** A column id is `CPC012_NEU_24H:BRD-A01960364-001-01-9:10`, while the compound table keys on `BRD-A01960364`. Join on the untrimmed form and it resolves a name for **1,446 of 13,875** in-scope signatures, leaving **one** usable after the shared-compound filter -- which looks exactly like a tissue L1000 never profiled. (An earlier version of this file put the 1 at the naming stage; the 1 is the shared-compound stage.) Trim to the first two hyphen-delimited tokens. Also note the cell line is the **second** underscore token of the plate name, and that `SKBR3` and `SKLU1` are a breast and a lung tumour line — a prefix test on `SKB` or `SKL` silently folds them into the muscle set, which is invariant 6's ban on substring matching with a concrete price.

**LINCS level 5 is range-readable and that is the cheap route to a per-gene direction** (`D-073`). `builds/LINCS2020/level5/level5_beta_trt_cp_n720216x12328.gctx` is **35,518,405,386 bytes**, uncompressed and unchunked, `float32`, matrix at offset **6144**, so one signature is 12,328 × 4 bytes at a computable offset and a few hundred signatures cost megabytes. Companions: `compoundinfo_beta.txt` 4.6 MB maps `pert_id` → `cmap_name`, `geneinfo_beta.txt` 1.1 MB maps `gene_id` → `gene_symbol`, and `cellinfo_beta.txt` is 38 KB. **Do not reach for `siginfo_beta.txt` (465 MB) or `instinfo_beta.txt` (675 MB) for this** — the column ids already carry plate, compound, dose and time. Bucket **listing is denied** (`AccessDenied`), so object paths have to be known rather than discovered; the ones above are verified. The `assert` on chunking and compression is load-bearing: a chunked matrix makes the byte arithmetic silently wrong rather than failing, which is `D-038`'s shape.

**No third source was found that is retrievable, independent, AND covers human brain or skeletal muscle at scale** (`D-073`, 2026-11-19). `D-073` assumed picking a third was routine. Five candidates were examined; **three were actually retrieved and measured**, and the two that were not are the two that fail hardest, so "retrieved and measured" is not a claim about all five.

| candidate | retrieved? | independent | human brain/muscle coverage |
|---|---|---|---|
| PharmOmics | **no** — 401 on every path | yes | unmeasured, because unretrieved |
| ChemPert | **no** — excluded before fetching | **no** — ingests L1000 level 3 | unmeasured |
| CTD chem-gene | yes, 1,034,172 human expression rows | yes — curated from papers, not arrays | **none: no tissue or anatomy column** |
| CREEDS | yes, both files, **5,170 records** | partly — GEO substrate, but `geo_id` makes a check possible | 382 brain/muscle records, **81 drugs, of which 13 human** |
| EBI Expression Atlas | yes, 4,562 experiments, 860 with a `compound` factor | partly — the matches are `E-GEOD-*` imports | **13** human differential experiments |

**Overlaps, measured both ways because the organism matters.** CREEDS ∩ RummaGEO ∩ L1000 in brain or muscle is **3 compounds** counting every organism (clozapine, dexamethasone and metformin — the last on a mouse record) and **1** restricted to CREEDS's human records (dexamethasone). The probe compares human L1000 against human RummaGEO, so **the human-only figure is the one that bears on it** and the rodent records cannot corroborate anything it measures. For comparison the two-source RummaGEO ∩ L1000 figure is 24 tissue-matched.

**CREEDS publishes two single-drug files and only one was read at first.** `single_drug_perturbations-v1.0.json` is the manually curated set, 17,836,091 bytes, **875** records; `single_drug_perturbations-p1.0.json` is the automated set, 87,060,413 bytes, **4,295** records. An earlier version of this file and of `D-073` said "875 records in total", which was wrong, and called the resulting overlap "an upper bound", which was wrong in the direction that mattered. The conclusion — CREEDS is too small to serve as a third arm for human brain or muscle — survives on the human-only count of 13 drugs; the stated measurement did not.

**CREEDS remains the best-shaped candidate and that is the useful part.** It is the only one carrying a signed per-gene value, an explicit control-sample list, a `geo_id`, and DrugBank and PubChem identifiers, so its compound identity does not rest on matching free text. If a fourth source is ever sought, that shape is the specification; the size to beat is 5,170 records of which 13 human brain/muscle drugs.

**CTD is the most independent of the five and the least usable here.** A direction with no tissue cannot serve a tissue-matched test. It also carries both `increases^expression` and `decreases^expression` for the same chemical-gene pair in **39,714 of 650,351 human pairs (6.1%)**, whose disambiguating context is exactly the column it lacks.

**PharmOmics is not retrievable, checked five ways on 2026-11-19** (`D-073`). `mergeomics.research.idre.ucla.edu` fails TLS hostname verification; the `...oarc.ucla.edu` host it renamed to answers **401 on every path** with **no `WWW-Authenticate` header** and a body of `{"detail":"Authentication required"}` -- so the application is refusing anonymous access rather than offering a login. There is no Zenodo deposit. `github.com/XiaYangLabOrg/pharmomics` is **58 KB of R and holds no signatures**. PMC and eScholarship refuse automated clients, but **the supplements ARE reachable** and saying otherwise was `D-023`'s error in this file: `ebi.ac.uk/europepmc/webservices/rest/PMC8957031/supplementaryFiles` returns a 3,054,882-byte zip in one request (`mmc1.pdf`, `mmc2`-`mmc5.xlsx`, 21-152 KB each). Inspected, they are summary tables and **not** per-gene signature matrices, so they do not rescue the probe -- which is the honest sentence, naming the route tried and what it held. **The positive control passed on the same client in the same session** — `rummageo.com` returns 200 — which is what makes this a claim about their server instead of `D-023`'s mistake of reading a failed fetch as evidence about the world. It may simply be down; re-check before concluding it is gone for good, and note that `D-073` named it as one of three, so its absence stops that probe rather than shrinking it.

**RummaGEO, fetched and measured 2026-11-19** (`D-073`). Bulk artifacts redirect from `minio.dev.maayanlab.cloud` to `s3.k8s.maayanlab.cloud`: `human-gse-processed-meta.json` is **16,858,293 bytes** and `human-geo-auto.gmt.gz` is **536,171,815 bytes**, so the metadata answers the denominator question for 3% of the download and should always be read first. Shape: `GSE -> {titles: {group: free text}, samples: {group: [GSM]}, silhouette_score}`. **There is no drug field, no gene field and no tissue field** — the perturbagen, its dose and the cell type are all inside one lowercased free-text title such as `caco 2 cells nutrient depleted bafa1 rep cell line wt nd+100nm bafilomycin a1`. Two consequences, both measured. **Name matching is dominated by things that are not pharmacology**: of 5,930 groups naming an approved drug, 3,208 are vehicle, media component, selection antibiotic or tet inducer, DMSO alone 2,442 and doxycycline 615, so an unfiltered count overstates the drug slice by **2.2x**. And **a direction needs a contrast**: 779 groups sit in studies with no untreated group at all, and scoring those would read a level as a change. After both filters the brain and skeletal-muscle slice is **110 and 24 groups, 46 drugs, 24 of them also in L1000's NEU/NPC/SKB** — and **109** with the tissue requirement dropped.

**Three sources surveyed 2026-11-19 for `D-073`'s direction-agreement probe, and not one has been retrieved.** Every count anyone quotes for them today comes from each project's own documentation read in a browser, which is not a retrieval: by invariant 4 a figure is quotable only once it exists on a dated cache key, and `D-023` is the record of what happens when a documentation claim is treated as a measurement. Two gotchas are already known and both are structural, not incidental:

- **ChemPert is not independent of L1000.** It ingests L1000 level-3 data, so same-sign agreement between the two is partly one source agreeing with itself. `D-073`'s probe excludes it for this reason despite it being by far the cheapest ingest of the three, and the Lead tier's "≥ 2 **independent** sources" rule would be unstatable with it in.
- **Independence has to be checked per claim, not per source.** RummaGEO and PharmOmics both derive from GEO and ArrayExpress, so two claims can share a study even when the sources are nominally distinct. The probe overlaps the GEO accessions behind each claim and drops any pair that shares one. PharmOmics is additionally weighted toward rat liver, so a human brain or muscle claim from it will be rarer than its headline signature count suggests — which is the most likely route to `D-073`'s *no denominator* outcome.

**Tahoe-100M, verified in detail.** 50 cancer cell lines. `drug_metadata` has **379 rows** — note the dataset card advertises ~1,100 perturbations, so that figure likely counts drug×concentration; do not quote 1,100 as a compound count. **Allopurinol is present** (`targets=XDH`, human-approved, PubChem CID 135401907). Metformin unconfirmed. `pseudobulk_differential_expression` is 4.09B rows of DESeq2-shaped output: `gene_name, baseMean, log2FoldChange, lfcSE, stat, pvalue, padj, plate, n_cells_trt, n_cells_ctrl, Cell_ID_Cellosaur, Cell_ID_DepMap, drug, concentration, concentration_unit, Cell_Name_Vevo`.

Because Tahoe is full-transcriptome, CDKL2 and ADSS2 are covered there regardless of L1000 landmark status — the two questions are independent.

**Do not scan Tahoe's parquet over HTTP.** DuckDB `httpfs` against a remote shard issues thousands of range requests, and HuggingFace rate-limits anonymous IPs at 3,000 requests per 300-second fixed window (`ratelimit-policy: "resolvers";q=3000;w=300`). One `probe --shards 3` exhausts it and returns HTTP 429 mid-query, which surfaces as a DuckDB `SerializationException` rather than anything resembling a network error. **Download whole shards and query them locally** — one request each instead of thousands — or authenticate with an `HF_TOKEN`. Shards are ~90 MB.

**Layout moved (checked 2026-10-22).** The DE tables and the metadata parquets now live under `metadata/`, not at the repo root: `metadata/pseudobulk_differential_expression/` (1,000 shards, 86.5 GB) and `metadata/gene_metadata.parquet`. The paths `tahoe_check/tahoe_probe.py` was written against return HTTP 404. Fixed in the probe. All four genes of interest are in the gene vocabulary — `CDKL5 ENSG00000008086`, `ADSS2 ENSG00000035687`, `CDKL2 ENSG00000138769`, `ADSS1 ENSG00000185100` — so *presence* was never the question; expression is.

**L1000 cell-line register (`D-067`, 2026-11-14).** GEO `GSE92742_Broad_LINCS_cell_info.txt.gz` (`data/benchmark/l1000_meta/`, fetched 2026-11-06) lists 98 cell lines, 70 with `sample_type == "tumor"`. It is the only source the pipeline uses to call a line a tumour line, because `D-063`'s transfer weights were measured on exactly that column. Load it with `--l1000-cell-info`. NEU and SKB are listed `normal`, NPC and SKL `primary`. A SigCom cell-line name missing from the file reports `NotListed` and carries no weight. The gene's rank in a hit signature comes from SigCom `fetch/rank` (rank 0 most decreased), one request per target, cached under `within=enrich-hits`.

### Knowledge-graph prior (Engine K, demoted)

| Source | Notes |
|---|---|
| Every Cure `matrix-scores` | 39,508,102 drug×disease rows, ~1,800 drugs × ~22,000 MONDO diseases, CC-BY, ~quarterly. Their own card says scores reflect "biological plausibility, not repurposing potential" |
| Every Cure `indications-list` | 2,780 curated pairs incl. ~700 off-label — the seed validation set |
| local TxGNN | ablations and explanation paths only; `txgnn/`, pinned env |

Two mandatory corrections before any Engine K output is used: a **promiscuity filter** (nafarelin, histrelin, nilotinib, tretinoin and pimozide rank top-100 for both a distal myopathy and an infantile encephalopathy) and **degree normalization** (sparse nodes float; oxypurinol outranks allopurinol by thousands of places for no biological reason; the identical-score block at 2.888651 is the degenerate case).

## Layer 3 — verification

| Source | Use | Note |
|---|---|---|
| **openFDA drug label** (`pharmacokinetics`, else `clinical_pharmacology`; `description`) | the peak blood level a label states, and the molecular weight to convert it (`D-087`) | Prose, not fields. Under `--exposure` the pharmacokinetics text of a label already fetched for the safety check is shown to a signed-in model, whose proposal is checked against that text; the weight is read by a fixed phrase with no model. Only for a compound whose label is its own (`D-078`) |
| **OnSIDES** | does this drug *cause* the phenotype? | >3.6M label-derived pairs from 47,211 labels. **Prefer over FAERS** — label text is causal by regulation, FAERS is co-occurrence |
| Open Targets pharmacovigilance | secondary direction signal | their own warning: a drug's indications routinely appear among its significant FAERS ADRs, so a naive veto discards correct candidates |
| DrugCentral | contraindications, age/sex-stratified AEs | cleaner direction check than raw FAERS |

## Benchmark

All four Every Cure files are CC-BY and ungated on HuggingFace. Verified 2026-10-22; see `D-018`.

| Set | Role | Status |
|---|---|---|
| `everycure/indications-list` | **positives** — 2,780 curated pairs (2,034 on-label / 634 diseases; 746 off-label / 377 diseases), MONDO-coded | downloaded, 105 KB |
| `everycure/matrix-scores` | **the baseline arm and both label families** — 39,508,102 rows, 24,371 diseases × 3,432 drugs. **Two row populations, see below** | downloaded, 11 shards, 3.6 GB |
| `everycure/drug-list` | drug id → name / DrugBank. Join key is `scores.source_ec_id` → `drug-list.id` (`EC:` ids), **not** `scores.source` (CHEBI) | downloaded, 2.5 MB |
| `everycure/disease-list` | MONDO metadata: `Orphanet:` xrefs, `speciality_*` flags, `is_cancer_or_benign_tumor`. **No gene column** — the gene comes from Orphanet | downloaded, 6.2 MB |
| Orphanet `en_product6` | **disease → causal gene**, with HGNC / Ensembl / SwissProt ids and a validating PMID. Distinguishes `(loss of function)` from `(gain of function)` associations — 5,421 / 1,222 / 214 | downloaded, 22 MB (`D-019`) |
| Orphanet `en_product4` | HPO annotations per disorder → `phenotypes_hpo` and the brain / skeletal-muscle tissue assignment | downloaded, 48 MB (`D-019`) |
| Orphanet `en_product9_ages` | inheritance mode → zygosity and sex | downloaded, 6.9 MB (`D-019`) |
| ClinVar `variant_summary.txt.gz` | **the variant per gene** — pathogenic, GRCh38, with HGVS name, review status and VariationID. Resolves `OQ-4`(b) without hand-curation | downloaded, 456 MB (`D-019`) |
| ~~ORDON~~ | **unusable as a negative set.** Real and downloadable (Zenodo `20694608`, md5 `e3370694421bb5dd2c2dea218bc662c7`), and the 793 diseases / 5,000 pairs figures are right — but it is **disease×disease** with no drug axis, keyed on `ORPHA_` codes. Cannot label a drug×disease pair | checked, rejected |
| Rare NMD set | positives, 7 neuromuscular disorders. Dryad (`10.5061/dryad.573n5tbpx`) blocks scripted download; a working mirror is `github.com/fotais/simpathic-computational-drug-repurposing`. 33 indications, **UMLS CUIs only** — needs a crosswalk | located, not ingested |
| RareAgent (230 diseases × 74 drugs) | positives from registered trials | **no data release**; arXiv:2510.05764 ships neither code nor data |
| DrugMechDB | mechanism-path format for output schema | in use (`D-017`) |

**Three traps in `matrix-scores`, all measured.**

1. **`rank_drug` vs `rank_disease`.** `rank_drug` ranks drugs within a disease (1..1,748 for our anchors); `rank_disease` ranks diseases within a drug (1,363..18,925). The baseline arm needs the former. Reading the latter would make every baseline look buried and every result look differentiating.
2. **`source` vs `source_ec_id`.** Scored rows join to `drug-list.id` on `source_ec_id` (`EC:` ids). `source` is a CHEBI CURIE and joins to `drug-list.translator_id`. Using one key for the other's population silently returns zero rows.
3. **Two row populations** (`D-019`). **39,444,648 scored rows** carry `rank_drug`, `source_ec_id` and the `ec_indications_list_*` labels (1,132 on-label / 493 off-label, 651 diseases). **63,454 label-only rows** carry *neither* `rank_drug` nor `source_ec_id` and hold **all** 25,046 `is_known_positive` and **all** 38,408 `is_known_negative` flags. The two label families are mutually exclusive — when one is set the other is NULL. So the known-negatives have no drug name and no MATRIX rank; they resolve to a name only through `drug-list.translator_id` (27,175 of 38,408, 71%, across 1,435 diseases) and **can never carry a baseline rank**. Counting labels without splitting these populations overstates the usable set by an order of magnitude.

The anchor diseases have **zero** `is_known_negative` rows, so specificity cannot be measured on them at all; the generated set (`D-019`) exists to fix that.

Without negatives, predictions correlate with training frequency at ρ≈0.61 and models just rank hub drugs (KG-Bench).

## Network reality

The cloud sandbox used for analysis reaches **package registries and GitHub only**. `clue.io`, `maayanlab.cloud`, NCBI FTP, the LINCS S3 bucket and `huggingface.co` all fail from its shell; HuggingFace is reachable only through the web-fetch path, which renders pages rather than downloading Parquet. The HF datasets-server `/rows` endpoint works for small configs; `/filter` and `/search` fail on the 4.09B-row table.

Practical consequence: **anything needing bulk download runs on a workstation, not in the sandbox.** Scripts in `tahoe_check/` are written for that.

**Updated 2026-10-22:** the current workstation session reaches `huggingface.co`, `zenodo.org`, `orphadata.com` and every API Layers 1–3 use. HuggingFace rate-limits hard — `HTTP 429` with `retry-after` — so bulk shards must be fetched sequentially with backoff, and `duckdb` `httpfs` remote scans of the 39.5M-row table get cut off partway. Download once, query locally.

Registration needed: clue.io full API (free account, API key) for authoritative landmark lookup — though the GEO file answers the same question without an account.
