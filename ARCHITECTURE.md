# Architecture v0.2 — An Evidence-First Repurposing Platform for Rare Monogenic Disease

*Canonical copy: `ARCHITECTURE.md` in this repo. Mirrored to the `drug_repurposing` Claude project.*
*v0.2, created 2026-10-09, last revised 2026-10-17. Supersedes v0.1 (2026-09-18) without discarding it. Author: Nate + Claude.*

**Scope decisions locked for this version** (from the 2026-10-09 review): internal research tool, no external deliverable yet. Literature + measured-signature engines built first. Every Cure MATRIX consumed as data, not as a framework. A measurable benchmark with negatives from day one.

## Status as of 2026-10-17

**Settled.** TxGNN evaluated on both anchor cases and the result recorded (section 1). Architecture restructured into the two-layer form (section 2). Stack decided: Rust with two Python boundaries (section 8).

**Verified but not yet acted on.** Tahoe-100M carries allopurinol in its compound panel, and its `pseudobulk_differential_expression` table has the exact schema the tissue-relevance test needs — `gene_name, baseMean, log2FoldChange, padj, drug, concentration, Cell_Name_Vevo`, 4.09B rows across 50 cancer lines. Probe scripts are in `tahoe_check/`.

**Open and blocking nothing yet.** The tissue-relevance test (open question 1) and the L1000 measurement-tier lookup for CDKL2/ADSS2 have scripts written but no results. Neither blocks Phase 1 scaffolding.

**Superseded 2026-10-22.** The cargo workspace in section 8 now exists and Phase 1 ships: all three layers and the benchmark harness, seven crates. `CLAUDE.md` carries the current state; this section records the status at the date in its heading.

## The whole thing, explained like you're five

Imagine a kid whose body has a broken instruction. One page in their recipe book is smudged, so one thing never gets made right, and that makes them sick. Inventing a brand-new medicine takes longer than that kid can wait. But there is already a big cabinet full of pills that doctors know are safe, because other people have been taking them for years. Maybe one of those pills helps, even though nobody made it for this kid.

Our program looks through that cabinet. The old plan had six detectives all searching at once. The new plan noticed something: searching the cabinet is really **two different jobs**, and we were doing them in one messy step.

**Job one: which page should we shout at?** The smudged page is broken, so shouting at it does nothing. But the recipe book has *twin pages* — relatives of the broken one that know some of the same tricks. So we ask: is there a twin that could do the job? Is it even on duty in the right part of the body? And here is the careful part — shouting too loud at any page can make a *different* kind of sick, so we check the ceiling before we pick. Sometimes the answer is "no good twin," and that's a real answer, not a failure. Then we look further down the chain for something else to fix.

**Job two: which pill shouts at that page?** This is where we learned something surprising. Twice now, we found the right pill — and *both times* it did not come from searching big lists. One came from a real experiment where someone put pills on real brain cells and measured what happened. The other came from one specific paper that somebody read carefully. The big-list searching gave us junk both times. So the new plan does the two things that actually worked *first*, and saves the list-searching for later.

**Then a grumpy detective tries to knock everything down.** He asks mean questions on purpose. *Are these really the same twin, or two kids with the same nickname?* — that mix-up almost ruined one of our answers. *Does this pill actually CAUSE the problem we're treating?* — the computer once suggested a pill that gives people seizures, for a seizure disease, because it only saw that the two words appear together a lot.

**Nothing leaves the room without four stickers.** Why this page. Which pill moves it, with a real number and where that number came from. Does it reach the right body part. Is it safe to push this direction. Three stickers out of four is not "pretty good" — it means the pill waits. Other people have tried this with only one sticker, and they were right about five to eleven times out of a hundred.

**And we grade ourselves on puzzles we already know the answers to** — including trick questions where the right answer is "none of these" — so we find out we're wrong *before* we tell a family something. The hardest rule is not fooling ourselves when a result looks good.

**One last thing: we're building it with a toolbox where the blocks only fit the right holes.** If someone tries to write down a guess and label it a fact, the toolbox refuses to snap together. The mistakes we already made become mistakes the thing cannot make.

## How data flows through the system

A case goes through three layers in order. Layer 1 picks which gene to push and in which direction, Layer 2 finds compounds that measurably move it, and Layer 3 tries to knock each candidate down and emits only those whose four evidence slots are all filled and passed. Sources are drawn where the code calls them (`crates/sources/src/`, used by `crates/layer1`, `layer2`, `layer3` and `bench`).

```mermaid
flowchart TD
    CASE[/"Case YAML in cases/ or bench/cases/: gene, variant, consequence, zygosity, target tissues, HPO phenotypes"/]

    subgraph WEB["External web APIs, all fetched through the cache"]
        HGNC("HGNC: gene symbols and accessions")
        ENS("Ensembl Compara: paralogs")
        GTEX("GTEx: expression by tissue")
        UNI("UniProt: domains and gene class")
        AF("AlphaFold: predicted structures")
        OT("Open Targets: mouse phenotypes, safety, pathways, drugs")
        PT("PubTator 3: relations, search, full text")
        IDX("Six paper indexes: Europe PMC, PubMed, PMC, PubTator, Crossref, DOAJ")
        PMC("PMC open-access store: article XML, tables, figure images, supplements")
        LINCS("SigCom LINCS: L1000 drug signatures")
        OFDA("OpenFDA: drug labels")
        EMAW("EMA: centralised medicines report, downloaded unless --no-ema")
    end
    CACHE[(".dr-cache/source/date/hash.json")]
    WEB -.->|"every response saved; a same-day re-run replays it"| CACHE

    subgraph READER["The reader: a model, never a scorer (invariant 5)"]
        LOC("Default: the open model on this computer, no account")
        TOOL("Or a signed-in tool: Claude Code, the Codex CLI")
        TRUST{{"Scored on the gold set? Only then may a reading fill Slot 2"}}
        LOC --> TRUST
        TOOL --> TRUST
    end

    subgraph LOCAL["Local files and compiled-in data"]
        RED[("Paralog double-knockout screen, built in unless --redundancy or --no-redundancy")]
        STR[("AlphaFold models staged in a scratch folder the run removes")]
        TIER[("L1000 cell-line register and gene index, built in")]
        OWN[("A --screens file or a data-library table: the only direct screen measurements a run reads")]
        PROJ[("This project's own hand-entered measurements: a record, read by no run")]
        TXG[("TxGNN prediction CSVs in txgnn/")]
        ONS[("Compiled in: OnSIDES label extractions")]
    end
    PDFR[["pdftoppm: renders a PDF page so a figure can be read"]]

    subgraph L1["Layer 1: which gene to push, and which way"]
        L1A["1a Variant gate: can a paralog route work for this variant?"]
        L1B["1b Score each paralog on 7 dimensions, as an interval over one weight vector"]
        L1C["1c Upregulation ceiling: is raising this gene safe?"]
        L1A --> L1B --> L1C
    end
    TM["Structure comparison, built in (TM-align): always runs"]

    subgraph L2["Layer 2: which drug moves that gene, and by how much"]
        EL["Engine L: literature"]
        ES["Engine S: measured expression signatures"]
        EP["Engine P: pathway downstream of the disease gene"]
        EK["Engine K: knowledge-graph prior, barred from Slot 2"]
    end

    subgraph SURV["Reading the literature: on unless --no-literature"]
        PIECE["Each paper in pieces: abstract, results, each table, each figure, each supplement"]
        CHECK["Check every reading against the piece: a verbatim quote, or an exact table cell"]
        PIECE --> CHECK
    end

    subgraph L3["Layer 3: try to knock each candidate down"]
        CAND["Candidate drug and target pairs from all four engines"]
        ISO["Isoform identity: is the claim about this exact gene?"]
        TIS["Tissue plausibility: measured in the right tissue?"]
        DIR["Direction and safety: does the drug cause the phenotype? Is it approved?"]
        EXP["Exposure: is the drug's peak blood level, read off its own label, at or above the dose that worked?"]
        CTR["Counter-evidence: PubTator relations that oppose the route, plus compiled-in audits"]
        CONTRACT{"Four-slot contract: all four slots filled and passed, and the drug approved?"}
        CAND --> ISO
        CAND --> TIS
        CAND --> DIR
        CAND --> EXP
        CAND --> CTR
        ISO -->|"Slot 2: effect size with citation"| CONTRACT
        TIS -->|"Slot 3: tissue context"| CONTRACT
        DIR -->|"Slot 4 and approval"| CONTRACT
        CTR -->|"a contradiction keeps Slot 2 empty"| CONTRACT
    end

    SORT{"Sort every record: nothing is hidden"}
    LISTS{{"reachable · delivery gap · unresolved · rejected, each record labelled"}}
    DM{{"Disease-model route: its own four slots, counted apart from the paralog route"}}
    SCREENS{{"Proposed screens: what to measure, and which slot a result would fill"}}
    STORE[("Evidence store, --store: every report, searchable months later. A sink; a run never reads it back")]

    subgraph BENCH["Benchmark harness: dr bench run"]
        LABELS[("Labeled sets and generated cases in bench/")]
        MATRIX[("MATRIX baseline CSV in data/benchmark/")]
        SCORE["Score recall, rejected negatives and abstention by stage, next to the MATRIX and TxGNN baselines"]
    end

    CASE --> L1A
    HGNC --> L1B
    ENS --> L1B
    GTEX --> L1B
    UNI --> L1B
    AF --> TM
    TM --> L1B
    OT --> L1B
    PT --> L1B
    RED --> L1B
    STR --> TM
    OT --> L1C
    PT --> L1C

    L1C -->|"ranked target genes"| EL
    L1C -->|"ranked target genes"| ES
    L1C -->|"disease gene"| EP
    L1C -->|"disease gene"| EK
    PT --> EL
    HGNC --> EL
    OWN --> ES
    LINCS --> ES
    TIER --> ES
    OT --> EP
    HGNC --> EP
    TXG --> EK

    IDX --> PIECE
    PMC --> PIECE
    PDFR --> PIECE
    TRUST --> CHECK
    CHECK -->|"an amount, verified against the article"| EL
    CHECK -->|"findings about a disease model"| DM

    EL --> CAND
    ES --> CAND
    EP --> CAND
    EK --> CAND
    OFDA --> DIR
    PT --> DIR
    EMAW --> DIR
    ONS --> DIR
    OFDA --> EXP
    TRUST --> EXP
    L1C -->|"Slot 1: target justification"| CONTRACT

    CONTRACT --> SORT
    EXP -->|"a blood level that reaches"| SORT
    SORT --> LISTS
    SORT --> SCREENS
    LISTS --> STORE
    DM --> STORE

    LABELS -->|"--live: each runnable case goes through layers 1 to 3"| CASE
    LISTS --> SCORE
    SCREENS --> SCORE
    MATRIX --> SCORE
    TXG --> SCORE
```

How to read it:

- **Solid arrows** carry data into the step they point at. A label on an arrow names what is passed; an arrow from inside the benchmark box back to the case means `dr bench run --live` runs each case through the same pipeline.
- **The dotted arrow** is the cache: every web response is saved under `.dr-cache/` keyed by source, query and date, so a same-day re-run replays it rather than fetching again.
- **Rounded boxes** are web APIs fetched live; **cylinders** are files on disk or data compiled into the binary; the **double-edged box** is an external program the code runs; **plain boxes** are processing steps; **diamonds** are gates; **hexagons** are what a run reports.
- A source or file whose label names a flag is read only when that flag is given. A flag spelled `--no-…` names something that happens **by default**, which the flag turns off. Without an input the step still runs and reports the affected part as unscored or unresolved.
- **Two things in the picture read nothing into a run.** `PROJ` is this project's own hand-entered measurements: they ship as its record of what it measured and no run reads them, so a run never starts out holding its own answer (`D-099`). The evidence store is a sink — a run writes its reports there and never reads one back, so recording cannot change what a run says.
- **The reader is a model and the scorer is not.** A model only retrieves, extracts and critiques (invariant 5); its reading fills Slot 2 only after that reader has been scored against the hand-read gold set, and an unscored reader fills nothing.
- **Every record is reported.** Since `D-086` nothing is hidden: each record is sorted into exactly one of the four lists and carries the labels that say how far to trust it. The four-slot contract still decides which drugs are *emitted*, and the benchmark, the store and the console's history still read that list.

## 1. What changed from v0.1, and why

v0.1 was right about the big things — evidence records as the atomic unit, multiple hypothesis engines, a Skeptic pass, deterministic ranking. Three things have changed since, and together they justify a restructure rather than an edit.

**The TxGNN runs settled a question we were guessing at.** Allopurinol ranks #7,077/7,957 on the CDKL5 node and metformin #7,408/7,957 on the ADSS1 node — bottom decile on two structurally different nodes. The CDKL5 node is fragmented and carries no gene edge; the ADSS1 node is about as clean as PrimeKG offers (one node, real gene edge, 16 HPO phenotypes). The miss survives both, so it is structural, not a coverage accident. Engine E is demoted from "broad prior that might surface mechanistic candidates" to "symptomatic formulary baseline plus a genuinely useful safety signal" (succinylcholine at #4 contraindication for a myopathy is a correct and clinically actionable call). It never proposes a mechanistic lead.

**Both real leads were found by a measured screen or a specific paper — not by database mining.** CDKL2 → allopurinol came from the Rarebase high-throughput screen in NGN2 glutamatergic neurons (2.53-fold, q = 0.059, viability 108%). ADSS2 → metformin came from Cheng et al. 2022 plus the ABclonal A6516 immunogen check that resolved "ADSS" to ADSS2/P30520. In both cases Stage 4's five-tier database search returned cytotoxic noise. This is the single most important empirical fact we have about our own method, and v0.1's build order contradicts it.

**The paralog-upregulation strategy is no longer unoccupied.** Falcucci et al., *Nature* 2025 (639:8054) demonstrated transcriptional adaptation in human cells — a premature termination codon in *DMD* triggers NMD of the mutant message and upregulates utrophin 1.5–2×, abolished by UPF1/SMG6 knockdown. Max Planck holds ERC Proof-of-Concept grant 101248503 (Sep 2025 – Feb 2027) building ASO-based paralog upregulation for DMD and LMNA laminopathies. And Nusrat & Wehrens (*Rare Dis Orphan Drugs J* 2026;5:27) explicitly call for "systematic searches for adapting genes." Separately, the CDKL5→CDKL2 hypothesis has direct published support we should be citing: *Mol Psychiatry* 2024;29:1844–56 (Crick), showing 15–20% residual EB2 pS222 in Cdkl5-KO brain, CDKL2 and ICK phosphorylating the same substrate, confirmed in double-KO mice.

The positioning line changes accordingly. Not "nobody is doing paralog compensation" — people now are. Rather: **the strategy exists, the four data layers it needs all exist separately, and nobody has joined them into a tool.** That is a better and more defensible claim, and it is one a working system can make true.

## 2. The core restructure: separate target selection from compound selection

v0.1 treated paralog compensation as an end-to-end engine: gene → paralog → drug. The evidence says it is two different problems with different failure modes, and collapsing them is what produced the weak Stage 4 output.

```
  INPUT                LAYER 1                 LAYER 2              LAYER 3          LAYER 4
  gene + variant   →   TARGET SELECTION   →    TARGET → COMPOUND →  VERIFICATION →   RANK
  + clinical           "which gene, and        "what raises/lowers  "is this real,   + evidence
    context             which direction?"       it, measurably?"     and safe?"        trace
```

**Layer 1 answers: what should we perturb, and which way?** Output is a small ranked set of (gene, direction, rationale) tuples — typically 1–5 per case. The disease gene itself when a functional allele remains; paralogs when it does not; downstream pathway nodes when neither is tractable. Paralog scoring lives *here*, as a target-selection heuristic. Its job is to tell us that CDKL2 is worth screening for, not to find allopurinol.

**Layer 2 answers: what approved compound moves that gene, in that direction, with a measurement behind it?** This is where the system has actually succeeded twice, and where v0.1 was thinnest. Two engines, both of which must produce a citable measurement.

The gain from the split is that Layer 1 can abstain loudly. "No druggable paralog; the useful target is downstream" is a clean, informative output that v0.1's chained design could only express as a failure.

## 3. Layer 1 — Target selection

### 1a. Case normalization and variant characterization

Thin, as in v0.1: gene → HGNC/Ensembl/UniProt, variant → HGVS, disease → MONDO/Orphanet/OMIM, phenotypes → HPO, current meds → RxNorm. No VCF ingestion; if we ever want it, delegate to Exomiser rather than building variant prioritization.

The one part that must be real is **molecular consequence**, because it gates everything downstream. Nonsense/frameshift/deletion with NMD → paralog and direct-upregulation routes both open, and the Falcucci transcriptional-adaptation result means a PTC case may *already* have partial paralog upregulation running, which is measurable and worth knowing before we try to add more. Missense with residual activity → direct upregulation preferred. Dominant-negative or hypermorphic → paralog upregulation is contraindicated; route to pathway and symptomatic engines only. Source these from VEP, AlphaMissense, SpliceAI by lookup.

Worked example: the N=1 patient is a 10kB deletion of CDKL5 exon 1, heterozygous, de novo. No functional allele to upregulate in the affected cells, no PTC to trigger adaptation — a clean paralog case, and the architecture should be able to say so from the variant alone.

### 1b. Paralog candidate scoring

Keep the six dimensions, but with two changes. **Actually run them** — v0.1's own ADSS1 writeup flags that human BLASTP was never executed, Foldseek was never run, and GTEx was substituted with HPA categorical labels. A dimension scored by proxy should report as unscored, not as moderate confidence.

And **add functional-redundancy evidence as a seventh dimension**, because it is the only experimental measure of whether two paralogs actually buffer each other. Sequence identity is a weak proxy for functional substitution; a CRISPR double-knockout is not.

**Corrected 2026-10-22 (`D-023`, superseding a wrong correction in `D-022`).** This paragraph is accurate: the screen is Flister et al., *"Mapping Genetic Interactions of All Paralogs in the Human Genome"*, bioRxiv `10.1101/2024.07.16.603642`, AbbVie authors, Supplemental Table S1 named `36K_paralog_enCas12_library`. It is now obtained and loaded — 35,108 pairs via `bench/extract/paralog_redundancy_flister2024.py`, and **both anchor pairs are in it**. An intermediate entry (`D-022`) claimed the 36,648 figure was mis-attributed; that claim came from a failed download, not from the literature, and is withdrawn. Dede et al. 2020 (`PMID:33059726`, 403 pairs) is a different, smaller screen and also loads.

**The limit is the assay, not the coverage.** These are proliferation screens in cancer lines. In NCI-H1299, ADSS1 and ADSS2 are expressed (4.25, 5.13) and their interaction is measurable; CDKL5 sits at 0.33 and CDKL2 at 0.68, so neither is transcribed and the screen cannot detect whether one buffers the other. Layer 1 gates on expression and reports `NotInformative` rather than scoring the null, because reading it as "no buffering" would assert a negative about neuronal biology from an experiment that could not test it.

**Consequence for this phase's success criterion:** half met. ADSS1 → ADSS2 now carries measured double-knockout evidence (dimension 7 = 0.35). CDKL5 → CDKL2 does not, and no existing screen can supply it; that needs a paralog knockout in a neuronal model (`OQ-9`).

No knowledge graph will help here — Monarch has orthologs but no paralog edges, and PrimeKG, RTX-KG2 and ROBOKOP have none either. This layer is ours to build from PANTHER families plus Ensembl Compara, annotated with the redundancy datasets above.

### 1c. The upregulation ceiling

Specific to this strategy and easy to under-weight: we are deliberately pushing a gene *up*, so the oncogenic/toxicity ceiling is a gating constraint, not a late safety note. CDKL2's EMT role in breast cancer and ADSS2's carcinogenic threshold are both already flagged in the source docs. Open Targets' curated target safety liabilities are the systematic source. A paralog that cannot be safely raised is not a target, and Layer 1 should drop it before Layer 2 spends anything on it.

## 4. Layer 2 — Target to compound

### Engine L — Literature, with directional relations

This is the engine that would have found Cheng 2022 unprompted, and it is first because it has the best track record on our own cases.

**PubTator 3** is the backbone: >1B annotations over ~36M abstracts and 6M full texts, weekly refresh, bulk-downloadable, and — the part that matters — its extracted relations are *typed and directional*. The vocabulary includes STIMULATE, INHIBIT, POSITIVE_CORRELATE, NEGATIVE_CORRELATE, CAUSE, TREAT across chemical/gene, chemical/disease and gene/disease pairs. The API's own worked example is "what chemicals reduce expression of JAK1?", which is our query shape inverted. **PaperQA2** (Apache 2.0, in-text citations bound to passages, Crossref/Semantic Scholar/Unpaywall metadata including retraction checks) supplies the citable narrative layer, run as a Python sidecar behind a JSON contract (section 8). **LitSense** finds the single supporting sentence when we need one.

Pipeline: PubTator relations for structured candidate claims → LitSense/Europe PMC for sentence-level evidence → PaperQA2 for the cited write-up. Every claim arrives as an evidence record with a PMID; an agent cannot assert without one.

**First test, before building anything else on top:** give it `CDKL2` and `ADSS2` cold and see whether it returns Khanal/Silvestre 2024 and Cheng 2022 without being told they exist. If it does not, the engine is not working and we should know that in week one rather than month three.

### Engine S — Measured signature

Two sub-modes, and the distinction between measured and imputed is load-bearing.

**Targeted upregulation query.** SigCom LINCS accepts a single gene and returns mimickers and reversers, with a documented API; Drug Gene Budger does exactly this query as its entire function; L2S2 covers 33,621 small molecules and 7,508 CRISPR KOs across 248 cell lines. All are L1000-derived.

**The landmark check is mandatory and goes first.** L1000 directly measures 978 landmark genes and infers the rest. Before trusting any z-score for CDKL2 or ADSS2, check membership. If the target is inferred, the record is tier-flagged as inference and needs confirmation from a direct-measurement source. This is precisely why the ADSS1 LINCS search returned actinomycin D and ixazomib — we were reading imputed values on a non-landmark gene and seeing cytotoxic noise.

**L1000 has three measurement tiers, not two.** The `pr_is_lm` flag marks the 978 directly measured landmarks, but `pr_is_bing` marks the larger "best inferred" set — genes whose imputation the Broad considers well supported. `lm=0, bing=1` is materially different from `lm=0, bing=0`: the first is usable with tier-flagging, the second is noise. Engine S records which of the three a target falls into and that value travels with the evidence record. Both flags are columns in GEO's `GSE92742_Broad_LINCS_gene_info.txt.gz`; `tahoe_check/landmark_check.sh` reads them.

**Measured confirmation sources.** Tahoe-100M (100M cells, ~1,200 compounds × 50 lines, full transcriptome, real scRNA-seq, open via Arc Virtual Cell Atlas) is the largest measured option — with the real caveat that every line is a cancer line, which is poor tissue relevance for neuronal and muscle phenotypes. scPerturb and GEO fill gaps. And the Rarebase NGN2 glutamatergic-neuron screen is the model of what we actually want: right cell type, measured, with viability. Where a target survives to this stage and no measured source covers it, **the correct output is a proposed screen, not a lower-confidence prediction.**

### Engine K — Knowledge-graph prior (demoted, retained)

Pull Every Cure's published scores rather than running our own: `everycure/matrix-scores` on Hugging Face, 39,508,102 drug×disease rows, ~1,800 drugs × ~22,000 MONDO diseases, CC-BY, refreshed roughly quarterly. One download, no Kedro/Spark/Neo4j dependency. Keep the local TxGNN install for ablations and explanation paths, but MATRIX is the production prior.

Its output is restricted to two uses: the symptomatic formulary baseline ("this is an epilepsy, here is what the formulary offers") and the contraindication signal. It is barred from proposing a mechanistic candidate. Note that Every Cure's own dataset card says the scores reflect "biological plausibility, not repurposing potential" — they agree with this framing.

Before any Engine K output is used, two cheap corrections, both of which our runs show are needed:

- **Promiscuity filter.** Score 20–30 deliberately unrelated diseases, compute each drug's median rank, persist a "universal top-k" list, down-weight accordingly. Our two runs already expose the set: nafarelin, histrelin, nilotinib, tretinoin and pimozide rank top-100 for both a distal myopathy and an infantile epileptic encephalopathy. An afternoon of work.
- **Degree normalization.** Sparse nodes float, dense nodes anchor. Oxypurinol outranks allopurinol by thousands of places for no biological reason — oxypurinol is sparsely connected in PrimeKG, allopurinol is firmly anchored to gout biology. The identical-score block at 2.888651 (nine 11β-HSD1 compounds collapsed to one embedding) is the degenerate case.

### Engine P — Pathway / downstream

Repair the consequence rather than the gene: NMDAR/GluN2B and EB2 phosphorylation for CDKL5, the purine nucleotide cycle for ADSS1. Worth building because the ADSS1 run surfaced a near-miss the pipeline should have made deliberately — D-ribose at #3,557 was historically given for AMPD1 deficiency, the *other* enzyme in the same cycle. A pathway-aware engine would reach AMPD1 as a comparator disease on purpose. Sources: Reactome, WikiPathways, Open Targets, ChEMBL/DrugCentral.

## 5. Layer 3 — Verification

The adversarial pass, with concrete rules rather than a general instruction to be skeptical. Each of these derives from an error already visible in our own documents.

**Isoform identity resolution.** Generalize the ADSS fix. Any time a source names a gene that has paralogs without specifying which, the claim is unresolved until the isoform is pinned — via the antibody's immunogen and UniProt accession (ABclonal A6516 → residues 1–280 of NP_001117.2 → P30520 → ADSS2), the primer sequence, or the accession in the methods. Unresolved isoform claims do not enter ranking. **Gene symbol history counts as isoform ambiguity.** HGNC renamed ADSS to ADSS2 and ADSSL1 to ADSS1; a pre-2021 source using the old spelling will silently fail to match a modern symbol lookup, and the failure looks like absence rather than error. Resolution is by stable accession (UniProt, Ensembl, NCBI Gene ID), never by symbol string. This single check is the difference between the metformin lead being real and being noise.

**Direction check.** Does this drug *cause* the phenotype we are trying to treat? Use **OnSIDES** (>3.6M medication–adverse-event pairs NLP-extracted from 47,211 labels, free, Tatonetti lab) rather than FAERS, because label text is causal by regulation whereas FAERS is co-occurrence. Open Targets warns explicitly that a drug's own indications routinely appear among its significant FAERS ADRs, so a naive veto rule discards correct candidates. Clozapine at #1 for epilepsy, penicillamine #3 and statins ~#400 for myopathy are the cases this catches.

**Stated vs. inferred.** The tier travels with the claim into the score and can never be silently promoted. "Metformin upregulates ADSS2 in rat skeletal muscle, qPCR + Western + IHC, Cheng 2022" and "AMPK activation plausibly regulates the PNC" are not the same claim and must not merge.

**Counter-evidence search.** Actively look for contradiction before ranking, not after. The oxypurinol case is the template: Dr. Frame's letter calls it a potent XO inhibitor; Sekine et al. 2023 (*JBC*) found it measurably *less* effective than allopurinol standalone, because re-oxidation weakens oxypurinol binding and allopurinol itself is required to re-form the tight complex. A system that surfaced only the first source would be actively misleading.

**Source-type tagging.** Expert correspondence, marketing material, preprint and peer-reviewed publication are different tiers. The oxypurinol document mixes all of them and is careful about it manually; the system must do it structurally.

## 6. The evidence contract

One rule, and it is the spine of the whole design:

> **A candidate is not emitted unless all four slots are filled, each with a source.**
>
> 1. **Target justification** — why this gene, this direction (paralog redundancy evidence, residual-allele status, or pathway position)
> 2. **Compound → target** — a measured or published effect with an effect size and a citation, isoform-resolved
> 3. **Tissue/context plausibility** — expressed in the right tissue, at the right developmental window, reachable by the drug (BBB for CNS)
> 4. **Safety direction** — label-based check passed, upregulation ceiling assessed, patient-specific interactions screened

A second route has its own four slots (`D-084`): a drug a paper reports improving a model of the disease itself, with no target gene named. Its slots are disease model, measured improvement, tissue context and safety direction; it is a separate candidate type, reported apart from the route above, and it emits nothing until the team sets a replication rule. The reader's accuracy is not measured and does not gate (the human's decision, 2026-12-10).

**Since `D-086` (2026-12-11) the four slots no longer decide what a reader sees**: every record is sorted into `reachable`, `delivery_gap`, `unresolved` or `rejected` and carries its approval, safety and evidence labels, and the emitted list this section describes is kept as detail beside those lists. The diagrams in this document predate that. Within the emitted list, an empty slot blocks emission; it does not lower a score. The failure mode this prevents is the one the field already demonstrated: the *npj Genomic Medicine* 2017 study (76 diseases, CMap + causal reasoning + a 310-compound fibroblast screen — the closest published prior art to our pipeline, and it included five explicit paralog-rescue designs citing SMN2/SMA) reported validation rates of 5% for CMap, 11% for the knowledge base, 9% for the screen. That is what filling only slot 2 produces. Their SLC39A14 case is also a useful warning: a predicted paralog rescue that on inspection would likely have *worsened* manganese depletion.

Every record carries subject, object, claim type, value/effect size, source (PMID or database + accession + query date), evidence tier, confidence, and the stated-vs-inferred flag. Every external query is cached with its result and timestamp so a case is auditable months later.

Output schema should follow **DrugMechDB** path format rather than a flat ranked list. Our product is a mechanism path — gene → paralog → compound → tissue → phenotype — and DrugMechDB is the only free labeled data in that shape (PathMOA extends it to 1,346 paths but sits behind IEEE DataPort).

## 7. The benchmark harness

A first-class component from day one, not a Phase 3 item — this follows directly from choosing measurable validation.

**Positives.** Every Cure's `indications-list`: 2,780 manually curated drug–disease pairs including ~700 off-label, MONDO-coded, CC-BY. Filter to Orphanet-tagged MONDO terms with a known causal gene to get the first 20–50. Supplement with the rare neuromuscular disorder set on Dryad (7 NMDs with a known-indications ground-truth file) and RareAgent's 100,000 Genomes Project construction (230 diseases × 74 drugs, positives from registered trials).

**Negatives.** ~~ORDON — 793 diseases, 5,000 maximally-distant pairs derived from the Orphanet Rare Disease Ontology — is the only principled rare-disease negative set I found.~~ **Corrected 2026-10-22 (`D-018`):** ORDON is real and its counts here are right, but it is a **disease×disease** network with no drug axis (`d1_disease_id, d1_disease_label, d2_disease_id, d2_disease_label, unique_key`, keyed on `ORPHA_` codes) and cannot label a drug×disease pair. Negatives come from MATRIX's own `is_known_negative` instead — 38,408 rows, same identifier space as the positives, already in the `D-003` download. The underlying point stands: KG-Bench showed that without negatives, predictions correlate with training frequency at ρ = 0.61 and models simply rank hub drugs.

**Baseline arm.** MATRIX scores for the same pairs, free with the download. The differentiating result we want is specifically: *pairs that the mechanistic route recovers and MATRIX ranks poorly.* That comparison is the entire scientific argument for the platform, and it costs one download plus a join.

**Measured 2026-10-22, and it raises the bar (`D-018`):** MATRIX is a much stronger baseline than TxGNN on the CDKL5 anchor. It ranks allopurinol **#56 of 1,748** drugs for `MONDO:0100039` — inside the top 3.2% — where TxGNN ranks it #7,077 of 7,957. So allopurinol/CDKL5 is a differentiating pair against TxGNN but **not** against MATRIX. Metformin/ADSS1 is #857 of 1,748, mid-pack. The harness therefore requires *every* covering baseline arm to bury a pair before counting it as differentiating; scoring against the least favourable arm would manufacture this project's headline result. MATRIX's own weaknesses show up elsewhere: it ranks ganaxolone, its curated on-label pair for CDKL5, #650, and ranks clozapine #31 for an epilepsy disorder.

**File the TxGNN runs as entries #1 and #2 now.** Input (gene + node ID + merge status), known answer, Engine K percentile, verdict = miss (expected). Also run a positive control where PrimeKG does have the answer with the edge masked — Pompe → alglucosidase alfa, or Duchenne → deflazacort — so we can distinguish "the method is weak" from "our cases are out of distribution."

### A note on the clinical anchor

Since the system's ranking will eventually be tuned against outcomes, the n=9 result needs to enter the benchmark at its true weight. It is an uncontrolled, open-label, off-label cohort with caregiver-reported seizure diaries and a −63.2% median change in 28-day major motor seizure frequency among 8 evaluable patients. Caregiver-reported seizure counts in open-label DEE cohorts carry large placebo and expectation effects, and the comparison to ganaxolone's ~38% is against a blinded RCT — different designs measured differently, so the two numbers are not comparable in the direction the slides use them. None of this makes the signal uninteresting; the mouse hind-limb clasping and marble-burying data point the same way, and the historical Togha/Zagnoni/Coppola allopurinol-in-epilepsy trials are real blinded evidence. But if we tune a ranker against "allopurinol worked, 63%," we will encode an effect size the Phase IIb is likely to regress toward. Record it as: positive label, uncontrolled open-label, effect size not usable as a target.

## 8. Stack and repo

**Rust, with a narrow and explicit Python boundary.** This is a better fit than it might first appear, because almost nothing this system does is model training. It is typed data plumbing, HTTP clients against a dozen biomedical APIs, large columnar files, text extraction with strict schemas, and deterministic scoring. Rust is strong at all five, and the one thing it is weak at — the scientific Python ecosystem — we need in exactly two places, both of which are already process boundaries.

### Why this actually helps, not just a preference

The evidence contract from section 6 stops being a convention enforced by code review and becomes a compile-time guarantee. The thing we most want to prevent — an inferred claim silently promoted to a stated one, or a candidate emitted with an empty slot — is precisely what sum types and a constructor-guarded builder make unrepresentable:

```rust
enum Provenance {
    Primary   { pmid: Pmid, figure: Option<String> },
    Database  { source: DbSource, accession: String, queried: DateTime<Utc> },
    Computed  { tool: String, version: String, params_hash: u64 },
    Inferred  { from: Vec<EvidenceId>, reasoning: String },   // can never become Primary
}

struct Candidate { /* private fields */ }           // only constructible via
struct CandidateBuilder {                            // the four-slot builder
    target_justification: Option<Evidence>,
    compound_to_target:   Option<MeasuredEffect>,    // effect size is non-optional
    tissue_context:       Option<Evidence>,
    safety_direction:     Option<SafetyVerdict>,
}
impl CandidateBuilder { fn build(self) -> Result<Candidate, MissingSlot> { /* ... */ } }
```

`Inferred` has no transition into `Primary` anywhere in the API surface. A `MeasuredEffect` cannot be constructed without an effect size and a source. The `GeneRef` type carries a resolved UniProt accession rather than a symbol string, which structurally prevents the ADSS1-vs-ADSS2 class of error from surviving to ranking — the isoform check becomes a parse step rather than a rule someone has to remember to apply. That is the single highest-value thing the type system buys us here, and it maps directly onto the two documented failure modes in our own source material.

Second real gain: the bulk data is genuinely large and Rust handles it without ceremony. MATRIX scores are 3.8 GB of Parquet (39.5M rows), PubTator 3's bulk FTP dump is larger, PrimeKG's `kg.csv` is ~1 GB. Polars is Rust-native, so reading, joining and filtering these is a first-class operation rather than a memory-pressure problem.

### Crates

| Concern | Choice |
|---|---|
| Async runtime, API orchestration | `tokio`, with a bounded semaphore per external host for rate limits |
| HTTP clients (PubTator, Europe PMC, SigCom LINCS, Open Targets, OnSIDES, Ensembl, UniProt) | `reqwest` + `serde_json`, one typed client module per source |
| Serialization, strict schemas | `serde`, `schemars` for the JSON schemas handed to the LLM as tool definitions |
| Columnar data (MATRIX parquet, PubTator bulk, PrimeKG) | `polars` / `arrow`, or embedded DuckDB via `duckdb-rs` for ad-hoc SQL over parquet |
| Evidence store | `sqlx` + SQLite, built as `crates/store` (`D-069`): `--store <path>` records every Layer 3 report a run produces, and `dr store` queries it by PMID, gene (including retired symbols) and compound |
| CLI | `clap` with subcommands per layer, so every stage is runnable standalone |
| Sequence work | `rust-bio` for parsing and alignment handling; BLASTP and Foldseek are external binaries we shell out to regardless |
| Errors, logging | `thiserror` / `anyhow`. **The span tree is not the provenance trace** (`D-051`): provenance is `dr_core::provenance::Provenance` on each claim plus invariant 4's dated cache, and no crate depends on `tracing`. Runtime observability is unbuilt and open as `OQ-21` |
| Testing | `insta` snapshot tests for engine outputs — the right shape for "did this refactor change what we emit for CDKL5?" |
| LLM calls | Typed client with tool-forced structured output; `schemars`-generated schemas per claim type |

**Drop Postgres and Docker Compose for now.** For a single-user internal tool, SQLite via `sqlx` holds the evidence store with no server to run, and DuckDB/polars handle the bulk analytics against parquet directly. That is one binary and a data directory. Postgres becomes the upgrade path when the LGS cohort work makes this multi-user; `sqlx` keeps that migration cheap. Similarly, no Prefect or Kedro — at this scale orchestration is a `tokio` task graph with a content-addressed cache keyed on `(source, query, date)`, which is maybe 200 lines and gives us the query-date provenance requirement for free rather than as a bolt-on.

### The Python boundary — exactly two places

**TxGNN stays Python, untouched.** It is pinned to Python 3.10 / torch 1.13 / DGL 0.9.1 because its code targets the pre-1.0 DGL API, and it is not portable. This costs us nothing: `run_cdkl5.py` already communicates by writing CSVs, so the interface is a file contract. The Rust side shells out, waits, and parses the result into typed records. Engine K is a demoted, occasionally-run ablation arm anyway — it does not belong in the hot path.

**PaperQA2 is the one real decision.** It is Python (Apache 2.0) with no Rust equivalent, and what it provides — in-text citations bound to specific passages, plus Crossref/Semantic Scholar/Unpaywall metadata including retraction checks — is exactly the provenance discipline Engine L exists to enforce. Two options:

- *Sidecar now.* Run it as a subprocess with a typed JSON contract. Gets the week-one falsification test (section 9) done fast, at the cost of a Python dependency in the critical path.
- *Reimplement later.* The retrieval-and-citation-binding loop against the same APIs is on the order of a few hundred lines of Rust. What we would lose is their tuned chunking and prompting, which is real but is also the part we would eventually want to own, given that citation binding is the core of our value.

Recommendation: **sidecar first, reimplement in Phase 2 if Engine L survives the week-one test.** Proving the engine works matters more than stack purity, and if it fails the test we will not have spent the reimplementation.

**Resolved 2026-10-22 (`D-021`), and the conditional fell the other way: the sidecar was never built and is moot.** Engine L passed the week-one test on 2026-10-18 (`D-014`) without it, so no Python ever entered the critical path. `sidecar/paperqa/` is not in the layout below and is not planned; passage-level citation binding, if wanted, is the Rust retrieval loop this section already costs.

Everything else that looked like a Python dependency is not one. BLASTP and Foldseek are command-line binaries. The ranking metrics we need (MRR, Hits@K, AUPRC) are a short module, not a scikit-learn import. The statistics in the scoring layer are arithmetic over evidence tiers.

### What we are giving up

Honest accounting: no notebooks for exploratory data work, which is a real loss when poking at a new result set — mitigate with `duckdb` CLI against the parquet outputs, and by making every CLI subcommand dump a tidy CSV. And if we later want to *train* the learnable ranker from Phase 3, that was written down as a Python job (or `burn`/`candle` if the model stays simple). **It turned out to need neither** (`D-072`): seven weights on a simplex, fitted by deterministic coordinate descent on a ranking loss, is a 35-line coordinate descent in `crates/rank` with no dependency — and the binding constraint is not the optimiser but the one informative ranking the labeled sets carry. Neither blocks Phase 1 or 2.

```
repro/                        cargo workspace
  crates/
    core/         evidence records, provenance types, store, content-addressed cache
    sources/      one typed client per external API, each with its own cache policy
    layer1/       variant consequence, paralog scoring, redundancy datasets, ceiling
    layer2/       engines: literature, signature, kg_prior, pathway
    layer3/       verification: isoform, direction, promiscuity, counter-evidence
    rank/         the dimension weight vector, the composite interval it
                  induces, and whether a labeled set can fit one (D-072)
    bench/        labeled sets, negatives, MATRIX baseline, metrics, regression runner
    store/        evidence store: SQLite over every Layer 3 report a run produced (D-069)
    cli/          clap entrypoint; every stage runnable standalone
  cases/          normalized case definitions (cdkl5_n1.yaml, adss1.yaml, ...)
  txgnn/          existing pinned Python subproject, unchanged
```

## 9. Build order

**Phase 1 — the two engines that have worked, plus the harness.** Cargo workspace scaffolding with the provenance and four-slot types from section 8 landed first — they are what every later crate compiles against. Then case normalization, the evidence store, Engine L (literature with PubTator 3 + PaperQA2), Engine S (SigCom LINCS/DGB with the landmark check), the isoform and direction verification rules, deterministic ranking, and the benchmark harness with ≥20 positives and ORDON negatives wired in.

*Success criterion:* given `CDKL5` and `ADSS1` as input with no hints, the system independently surfaces Silvestre/Khanal 2024 and Cheng 2022, resolves the ADSS isoform ambiguity on its own, and emits allopurinol and metformin as four-slot-complete candidates — while scoring measurably on the labeled set against the MATRIX baseline.

*Measured 2026-11-16 (`D-070`), both arms, one cache date.* **Three of the four halves survive blinding and one does not.** Blind -- the only arm since `D-099` -- Engine L retrieves `PMID:36058289` (Cheng 2022) for ADSS2 and `PMID:38326557` (Silvestre 2024) for CDKL2 on its own; the ADSS ambiguity is **detected** (`unresolved`, "matched via pre-rename/alias symbol ADSS") and **not resolved**, since the antibody-immunogen chain that resolves it is a hand-entered constant (`D-057`); both anchors **abstain**, with Slot 2 the empty slot. On the curated arm, which `D-099` removed, both emit and allopurinol ranks 1. Scoring works in both arms and `differentiating_pairs` is empty in both (`OQ-5`). **The build is complete; the criterion was met only on the arm holding two of its own answers, and that arm no longer exists.**

**Phase 2 — Layer 1 properly, and the prior.** Paralog scoring with all seven dimensions actually computed (real BLASTP, Foldseek, GTEx TPM, DepMap/enAsCas12a redundancy), the upregulation ceiling, Engine K with promiscuity filter and degree normalization, Engine P.

*Success criterion:* on CDKL5 input, CDKL2 ranks top paralog on computed evidence rather than cited evidence; the system reaches allopurinol through Layer 1 → Layer 2 without being told which paralog to look at.

*Measured 2026-11-16 (`D-071`); the build ships and the criterion is **not met**.* It has two halves with different answers. **Computed-evidence ranking: not decidable, and no experiment settles it** — ablating cited dimensions, CDKL1 0.584 leads CDKL2 0.542 with intervals overlapping by 0.346 and the lead contested by 22 of 25 (`D-047`, reproduced). In that arm a cited dimension is dropped *because* it is cited, so its weight sits in the ceiling and no measurement refills it: scoring every genuinely unscored dimension at its best value still leaves CDKL2's floor 0.104 short of CDKL1's ceiling. It is settled only by finding a **computed** source for `substrate_overlap` and `published_compensation`. **Reaching allopurinol: the paralog clause is met and the compound clause is not.** Layer 1 ranks CDKL2 first unaided — no code path in `crates/layer1/src` branches on the symbol — but blinded -- the only arm since `D-099` -- the paralog route does not reach allopurinol (none of the 13 literature and 6 signature compounds for CDKL2 is it), while Engine P does surface it against XDH; curated, it arrives through the compiled-in Rarebase row that names the pair. Separately, `OQ-9`'s assay on CDKL2 and CDKL1 would make CDKL2's **baseline** #1 decided against all 25 rather than 24 of 25, iff CDKL2 scores no more than 0.034 below CDKL1 — a different question from the one above.

**Phase 3 — learnable ranking and hardening.** Trainable weights once the labeled set supports it, held-out validation, provenance hardening, and whatever access control the foundation-facing use case will need.

*Measured 2026-11-16 (`D-072`); three of the four are built, the first is built and refused, and the refusal is the result.* **Trainable weights: the precondition is not met, and the gap is hand-curation.** The only trainable parameters in this system are Layer 1's seven dimension weights, and a weight is moved by a ranking — a named correct paralog with at least one rival — not by a label. Both labeled sets label *drugs*, and a drug label says nothing about which target the drug should have been reached through: the generated set names **0** paralog answers across 32 entries, and the anchor set names 2, of which ADSS1 → ADSS2 is first in a field of one (Compara returns exactly one human paralog) and so constrains nothing. **One informative ranking, against a bar of twelve** — one per free parameter to fit, one per free parameter held out, a floor from parameter counting and not a sufficiency guarantee — and that one ranking is circular: the paper that makes CDKL2 the answer also scores two of its dimensions, 0.30 of the scale. `dr rank fit` is built, recovers a known vector from synthetic rankings, and refuses here with the arithmetic stated; there is no `--force`. **Held-out validation: built**, as distinct `TrainSplit` and `HeldOut` types with no conversion between them, so a fit cannot score itself on what it trained on. **Provenance hardening: built.** A `WeightVector` carries whether its numbers were designed or fitted and `Designed` is valid only for the seven numbers in `crates/rank/src/weights.rs` — which is their only source, since §3.1b argues for the seven *dimensions* and states no weight (`OQ-33`); `Layer1Report` and the evidence store (schema 2) now record the arm and the scale every composite is a share of, instead of leaving both as free text inside a command line. A `Decided` verdict turns out to be a share of the weight vector too (`D-047` did not say so): concentrating the scale on dimensions two candidates both measured can turn an undecided order into a decided one with nothing new measured, and so can moving weight onto a dimension only the **leader** measured — `D-072` first claimed the latter was impossible and that is withdrawn; what holds is that a `Decided` verdict always requires a surplus on a dimension both scored. **Access control: not built, and that is a decision.** `dr store disclosure` reports what a stored run holds about a patient before anyone shares the file; who may read it is `OQ-32` and needs the Foundation's requirement first, per `D-001`.

## 10. Open questions

- **Tissue relevance in Layer 2.** Tahoe-100M is the only large measured compound-perturbation resource and it is entirely cancer lines, which is poor ground for neuronal and muscle targets. The proposed resolution is to demote cancer-line data from *evidence* to *prior*: it never fills slot 2, but it can shortlist compounds worth screening. Confirmed feasible — allopurinol is in Tahoe's panel and the DE table has the needed columns — so the question is now empirical and testable with `tahoe_check/tahoe_probe.py`. The pre-check is whether CDKL2 is expressed in those 50 lines at all; if `baseMean` is at or near zero, the answer is that screens are a standing budget line rather than an exception, and Layer 2's output for an uncovered target is a proposed screen panel rather than a prediction. Not yet run.
- **Transcriptional adaptation as a screenable readout.** If PTC-driven cases already run partial paralog upregulation endogenously (Falcucci), is baseline paralog expression in patient cells a measurable stratifier — i.e. does the platform have a cheap assay that predicts who will respond?
- **Where the LGS cohort fits.** De-identified monogenic variants at cohort scale is a different workload than one case at a time. Worth deciding now whether Layer 1 should run in batch over a variant list and report paralog tractability as a population summary.
- **Negative results as output.** "No druggable paralog, no measured upregulator, here is why" is genuinely useful to a family and to us. Should it be a first-class report type?
