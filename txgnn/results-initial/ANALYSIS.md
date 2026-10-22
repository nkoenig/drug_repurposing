# TxGNN on CDKL5 Deficiency Disorder — Results and Analysis

*Run date: 2026-10-05. Pretrained TxGNN (complex_disease split, seed 42) on PrimeKG; 7,957 drugs scored against 15 disease nodes. Raw outputs in `txgnn/results/`.*

## The one-paragraph version

TxGNN does **not** find allopurinol. It ranks it in the bottom 5–10% of all 7,957 drugs on every CDKL5-relevant disease node (#7,077 of 7,957 on the "CDKL5 disorder" node, #7,558 on the merged DEE node), with a strongly negative score (−3.0 against a median of −0.4). Febuxostat and metformin land in the same basement. What TxGNN *does* do well is recover the standard anti-seizure medications — topiramate #8, zonisamide #5, rufinamide #11, clobazam #82, vigabatrin #148 — which is exactly the "what treats epileptic encephalopathy in general" prior we predicted, and exactly the drug class CDD patients have already failed. The result is a clean demonstration of the architecture doc's central claim: a knowledge-graph prior is a useful symptomatic baseline but is structurally blind to the paralog-compensation mechanism, because no edge in any knowledge graph encodes "upregulates a functional paralog of the broken gene."

## 1. What PrimeKG knows about CDKL5

This matters more than the rankings, because it bounds what any graph method can infer.

**The node named "CDKL5 disorder" has no gene edge.** Its only connections are six `disease_disease` ontology links (to developmental and epileptic encephalopathy, X-linked syndromic intellectual disability, motor stereotypies, tremor, pervasive developmental disorder). No phenotypes, no genes, no drugs. TxGNN's prediction for this node is therefore inherited almost entirely from its ontology neighbors.

**The CDKL5 *gene* points at 14 other disease nodes**, which split into three groups:

| group | nodes | comment |
|---|---|---|
| epilepsy family | epilepsy, partial epilepsy, partial motor epilepsy, visual epilepsy, West syndrome, DEE (merged) | the biologically relevant ones |
| Rett family | Rett syndrome, atypical Rett syndrome, Angelman syndrome | historical "atypical Rett" classification of CDD |
| cancers | colorectal cancer / carcinoma / neoplasm, ovarian serous adenocarcinoma, metastatic melanoma | association/expression noise, not causal |

The DEE node is PrimeKG's merge of **87 OMIM/MONDO identifiers** (DEE1 through DEE-whatever) into one node. So the single most relevant node for CDKL5 represents the entire early-infantile epileptic encephalopathy family, not CDKL5. The gene is one of dozens pointing at it.

**Pre-existing drug edges.** None of the watch-list drugs (allopurinol, oxypurinol, febuxostat, ganaxolone, metformin) has any drug–disease edge to any of these nodes, so their scores are true zero-shot predictions. The nodes that do have drug edges are telling: West syndrome and DEE's "known" treatments in the graph are almost entirely **corticosteroids and ACTH** (prednisolone, dexamethasone, tetracosactide, …) plus vigabatrin, cannabidiol, and stiripentol. The generic "epilepsy" node carries 46 indications and 620 contraindications. Ganaxolone (approved for CDD in March 2022) is absent — PrimeKG predates it.

## 2. Where the watch-list drugs land (indication relation, rank of 7,957)

| drug | CDKL5 disorder | DEE (merged) | West | Rett | atypical Rett | epilepsy |
|---|---|---|---|---|---|---|
| **allopurinol** | #7,077 | #7,558 | #7,377 | #7,220 | #7,252 | #7,355 |
| febuxostat | #7,452 | #7,671 | #7,610 | #7,584 | #7,594 | #7,390 |
| metformin | #5,789 | #7,548 | #7,438 | #7,254 | #7,269 | #7,318 |
| oxypurinol | #3,617 | #1,064 | #451 | #602 | #614 | #6,615 |
| ganaxolone | #3,515 | #1,823 | #3,347 | #3,691 | #3,629 | #576 |
| fenfluramine | #5,802 | #4,661 | #3,649 | #3,689 | #3,802 | #5,921 |
| topiramate | **#8** | #69 | #42 | #29 | #27 | #139 |
| vigabatrin | #148 | **#8** | **#7** | **#6** | **#6** | #2,197 |
| clobazam | #82 | #67 | #279 | #395 | #330 | #5,888 |
| lamotrigine | #181 | #185 | #103 | #128 | #123 | #373 |
| cannabidiol | #652 | #131 | #774 | #623 | #524 | #5,839 |
| levetiracetam | #3,022 | #32 | #43 | #100 | #85 | **#7** |
| valproic acid | #4,626 | #6,189 | #3,812 | #1,506 | #1,785 | #5,558 |

Reading this: the xanthine-oxidase inhibitors (allopurinol, febuxostat) are consistently among the *least* likely drugs the model can imagine for any epilepsy node. Metformin, the ADSS1 lead, is equally buried. The approved CDD drug ganaxolone sits mid-pack everywhere except the generic epilepsy node. Meanwhile the standard broad-spectrum ASMs cluster near the top, especially on the Rett/West/DEE nodes.

The one oddity is **oxypurinol** at #451–#614 on West/Rett/DEE — far above its parent compound. This is almost certainly an artifact rather than signal: oxypurinol is a sparsely connected node in PrimeKG (few targets, no indications), so its embedding is generic and lands near the middle of everything; allopurinol, by contrast, is richly connected to gout/hyperuricemia/tumor-lysis biology, which pulls it firmly *away* from epilepsy. Sparse nodes float; dense nodes get anchored. Do not read the oxypurinol rank as support for the oxypurinol program.

## 3. What TxGNN ranks at the top, and why

**CDKL5 disorder node, top 15 (indication):** clozapine, ziconotide, ondansetron, histrelin, zonisamide, yohimbine, fosphenytoin, topiramate, acitretin, foscarnet, rufinamide, dolasetron, methadone, isoniazid, ibutilide.

**DEE / West / Rett nodes, top 15:** histrelin, nilotinib, nafarelin, tretinoin, dasatinib, vigabatrin, carbetocin, zonisamide, oxcarbazepine, gefitinib, crizotinib, ceritinib, ponatinib, piperaquine, tafenoquine.

Three distinct things are going on in these lists, and separating them is the actual value of the exercise.

**Real signal: anticonvulsants.** Zonisamide, topiramate, rufinamide, fosphenytoin, oxcarbazepine, vigabatrin, lamotrigine, clobazam. The model has correctly learned that this disease family is treated with ASMs. This is the symptomatic, quality-of-life-relevant layer, and it is the part of TxGNN's output that belongs on the evidence board — as a low-tier prior that says "this is an epilepsy, start from the ASM formulary," which a clinician already knows.

**Directionality failure: clozapine #1.** Clozapine is the single most seizure-provoking antipsychotic in clinical use; it *lowers* seizure threshold and is effectively contraindicated in epilepsy. It ranks #1 for both the CDKL5 node and the generic epilepsy node because the knowledge graph has many edges linking clozapine to seizure phenotypes, and a link-prediction model cannot tell "causes" from "treats" when both produce a drug–phenotype association. Ondansetron, yohimbine, and methadone in the same list are the same failure (all lower seizure threshold or appear in seizure-adverse-event data). This is the exact error the Skeptic stage in the architecture is designed to catch: association ≠ therapeutic direction.

**Graph-structure artifacts: kinase inhibitors, GnRH agonists, retinoids.** Nilotinib, dasatinib, gefitinib, crizotinib, ceritinib, ponatinib, lorlatinib — a wall of oncology kinase inhibitors — top the DEE/West/Rett lists. Two causes: (a) CDKL5 is a kinase, so protein-similarity edges pull kinase-inhibitor neighborhoods toward any disease the gene touches, and (b) five of CDKL5's fourteen gene–disease edges go to cancer nodes, dragging the gene's embedding toward oncology. Histrelin and nafarelin (GnRH agonists, used for precocious puberty — a documented comorbidity in Rett/DEE) are phenotype-overlap leakage. Tretinoin/acitretin and the off-label lists full of unnamed adamantyl-carboxamide compounds (11β-HSD1 inhibitors) trace back to the steroid/ACTH edges on West and DEE: the model learned "this disease family → corticosteroid axis" and generalized to steroid-pathway chemistry. All explainable, none actionable.

**Contraindication lists** are dominated by cephalosporins, natalizumab, and antithyroid drugs — generic drug-class contraindication patterns, not disease-specific. Low information.

## 4. What this means for the platform

1. **Engine E (knowledge-graph prior) is validated as a *symptomatic* baseline and falsified as a *mechanistic* discovery tool for this case.** It reliably surfaces ASMs; it cannot see paralog compensation. Allopurinol at the 5th–10th percentile is the expected, and useful, result. This slide writes itself.

2. **Node resolution must be recorded as provenance.** "TxGNN score for CDKL5" is meaningless without saying *which* node — the gene-less MONDO node, the 87-way merged DEE node, or the Rett node. The Evidence Record for any KG-derived claim needs the node ID, its edge count, and its merge status. This run would have been silently wrong if we had only queried the name-matched node.

3. **Gene–disease association edges need tiers.** CDKL5 → colorectal cancer and CDKL5 → melanoma are real edges in PrimeKG (expression/GWAS associations) that actively corrupt the model's view of what CDKL5 does. Our own paralog and pathway engines must distinguish causal (OMIM/ClinGen) from associative (GWAS/expression) gene–disease links and weight them accordingly.

4. **The Skeptic stage is not optional.** Clozapine at #1 is a textbook direction error that a human catches in one second and a link predictor never will. Any candidate from Engine E should pass through an automated check against adverse-event and contraindication sources before it reaches the ranking layer.

5. **Sparse-node inflation is a known bias to correct for.** Oxypurinol outranking allopurinol by thousands of places, for no biological reason, means raw TxGNN ranks need normalizing by node degree (or at least flagging) before they are comparable across drugs.

6. **PrimeKG is stale for rare disease.** No ganaxolone, no CDKL5 gene edge on the CDKL5 node. If Engine E is worth keeping, it should run on a refreshed graph (Every Cure's MATRIX merge of ROBOKOP/RTX-KG2/SPOKE/PrimeKG is newer and broader) and we should expect to patch in disease-specific edges ourselves.

## 5. Suggested next steps

- Rerun on the ADSS1 node (`python run_cdkl5.py --query ADSS1 --gene ADSS1 --watch metformin`) to get the second data point for the same slide.
- Pull TxGNN's GraphMask explanation paths for the top-10 CDKL5-node hits; confirming that clozapine's path runs through seizure *adverse-event* edges would make the directionality point airtight.
- Try the same query against Every Cure's published MATRIX drug×disease scores for comparison — different graph, different model, same question.
- File this run as the first entry in the platform's validation set: input = CDKL5 (gene + MONDO), known answer = allopurinol, Engine E result = percentile 7–11, verdict = miss (expected).
