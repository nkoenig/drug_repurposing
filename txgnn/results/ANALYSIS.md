# TxGNN on ADSS1 Myopathy — Results, Analysis, and Next Steps

*Run date: 2026-10-05. Pretrained TxGNN (complex_disease split, seed 42) on PrimeKG; 7,957 drugs scored. Query: `--query ADSS1 --gene ADSS1 --watch metformin`. Raw outputs in `txgnn/results/`; the CDKL5 run is in `txgnn/results-initial/` and analyzed in the companion doc.*

## The one-paragraph version

Same story as CDKL5, cleaner data. TxGNN ranks **metformin #7,408 of 7,957** (bottom 7%, score −3.7 against a median of −0.4) for ADSS1 myopathy. The platform's mechanistic lead — metformin → AMPK → ADSS2 upregulation, supported by the antibody-verified Cheng 2022 finding — is invisible to the knowledge graph, exactly as the CDKL5→CDKL2→allopurinol chain was. What TxGNN *does* do is recognize "this is a myopathy" from the node's 16 HPO phenotypes and pull in real myopathy therapeutics by phenotype similarity: alglucosidase alfa (Pompe enzyme replacement) #9, vitamin E #13, deflazacort #29, ataluren #32, prednisone #89 (and #1 off-label), plus a correct and clinically important **succinylcholine contraindication at #4**. It also repeats the same two failure modes as the CDKL5 run — direction errors (penicillamine #3, statins ~#400, both *cause* myopathy) and a fixed set of promiscuous drugs that top the list for every disease. Two runs, two diseases, one consistent profile: good symptomatic/safety prior, zero mechanistic reach, predictable artifacts. That consistency is the useful result.

## 1. What PrimeKG knows about ADSS1 myopathy

This node is a much cleaner test than CDKL5 was.

- **One node, correctly linked.** The ADSS1 gene points at exactly one disease node, "myopathy, distal" (PrimeKG id `8049_14877`, a merge of two OMIM entries — almost certainly ADSS1 myopathy / distal myopathy 5, OMIM 617030, plus a sibling). No cancer noise, no fragmentation across named nodes. The gene→disease edge is present.
- **Phenotype-rich, drug-empty.** The node has 16 `disease_phenotype_positive` edges (distal muscle weakness, elevated CK, rimmed vacuoles, steppage gait, calf hypertrophy, infantile onset, facial palsy, …), one gene edge, one `disease_disease` edge to the generic "distal myopathy" node, and **zero drug edges**. So every score below is true zero-shot inference, driven almost entirely by phenotype overlap with other myopathies.
- **Merge caveat.** The node also carries both "autosomal dominant inheritance" and "autosomal recessive inheritance" phenotypes — the fingerprint of a merged node spanning two distinct genetic entities. ADSS1 myopathy is recessive; the dominant phenotypes belong to its merge partner. Mild contamination, worth recording.

## 2. Where metformin and other relevant drugs land

| drug | why it matters | indication rank (of 7,957) | off-label | contraindication |
|---|---|---|---|---|
| **metformin** | platform's ADSS1 lead (AMPK → ADSS2) | **#7,408** | #3,386 | #7,495 |
| allopurinol | cross-check from CDKL5 case | #5,307 | #6,030 | #7,349 |
| alglucosidase alfa | Pompe disease ERT — a real metabolic-myopathy therapy | **#9** | #5,109 | #3,107 |
| vitamin E | vitamin E–deficiency myopathy | **#13** | #4,962 | #5,601 |
| deflazacort | approved for Duchenne | **#29** | #5,589 | #6,281 |
| ataluren | approved (EU) for nonsense-mutation Duchenne | **#32** | #6,319 | #5,294 |
| prednisone | standard for inflammatory myopathy | #89 | **#1** | #2,486 |
| coenzyme Q10 | mitochondrial-myopathy supplement | #1,026 | #396 | #732 |
| ribose | historical AMPD1-deficiency supplement (purine nucleotide cycle!) | #3,557 | #1,804 | #603 |
| creatine | generic myopathy supplement | #5,038 | #2,730 | #4,051 |
| **succinylcholine** | contraindicated in myopathies (hyperkalemia / rhabdomyolysis) | #6,400 | #6,075 | **#4** |
| simvastatin / atorvastatin | *cause* myopathy | #407 / #367 | — | #5,026 / #4,375 |

Three readings of this table:

**The mechanistic lead is buried.** Metformin's score (−3.7) is lower than allopurinol's was on the CDKL5 node (−3.0). The model has a strong, confident prior that metformin — a diabetes drug with dense edges to metabolic/endocrine disease — has nothing to do with a distal myopathy. No knowledge graph edge connects metformin to the purine nucleotide cycle in muscle; the only path is through the Cheng 2022 paper, which exists in PubMed but not in PrimeKG. This is Engine F (literature mining) territory, and it's a second clean example of the gap.

**Ribose is the near-miss worth noticing.** D-ribose at #3,557 is unremarkable on its own, but it's the one drug in the list whose rationale touches the same biology as ADSS1 — it was historically given for AMPD1 (myoadenylate deaminase) deficiency, the *other* enzyme in the purine nucleotide cycle. The model has no idea; it got there by generic "myopathy supplement" similarity. A pathway-aware engine (Engine C) would make that connection deliberately and would also surface the known AMPD1-deficiency literature as a comparator disease for ADSS1. Worth a note on the evidence board.

**The symptomatic prior is real and decent.** Pompe ERT, Duchenne drugs, corticosteroids, and vitamin E at the top of a myopathy query is a sensible shortlist for "what do clinicians give muscle-disease patients." None of it corrects ADSS1 deficiency, but deflazacort/prednisone-class anti-inflammatory support is exactly the kind of quality-of-life intervention your definition of "treatment" includes. For the ADSS1 Foundation conversation, "has anyone tried a steroid trial?" is a legitimate question this run raises.

## 3. Top of the lists, and what is real vs artifact

**Indication top 10:** tiopronin, dinutuximab, penicillamine, belimumab, sofalcone, camostat, climbazole, nafarelin, alglucosidase alfa, troxipide.

**Off-label top 5:** prednisone, tretinoin, erythropoietin, then the same block of unnamed adamantyl/trifluoromethyl compounds (11β-HSD1 inhibitors) seen in every CDKL5 off-label list, all with the identical score 2.888651.

**Contraindication top 5:** ceftibuten, inotersen, cefprozil, succinylcholine, volanesorsen.

Separating signal from noise, the pattern from CDKL5 repeats almost exactly:

**Real signal.** Alglucosidase alfa, vitamin E, deflazacort, ataluren, prednisone/methylprednisolone/dexamethasone, erythropoietin (anemia-of-chronic-disease logic), and the succinylcholine/gantacurium contraindications. Inotersen and volanesorsen at #2 and #5 contraindication are antisense oligos for amyloid/lipid disorders with known adverse-event profiles — generic, not myopathy-specific.

**Direction errors (association ≠ treats).** Penicillamine #3 and tiopronin #1 are thiol chelators with well-documented drug-induced myopathy and myasthenia as adverse effects. Statins at #367–#407 for *indication* are the clearest case: the most common cause of drug-induced myopathy, ranked as a plausible myopathy treatment. Same mechanism as clozapine #1 for epilepsy — the graph records drug↔phenotype association without direction, and a link predictor reads any association as therapeutic. The Skeptic stage would catch all three by cross-checking adverse-event sources.

**Promiscuous "universal" drugs.** Comparing top-100 indication lists across three unrelated nodes (ADSS1 myopathy, CDKL5 disorder, DEE) exposes a fixed set of drugs that rank highly for everything:

| drug | ADSS1 | CDKL5 | DEE | class |
|---|---|---|---|---|
| nafarelin | #8 | #26 | #6 | GnRH agonist |
| histrelin | #47 | #4 | #1 | GnRH agonist |
| nilotinib | #21 | #64 | #2 | kinase inhibitor |
| tretinoin | #81 | #34 | #4 | retinoid |
| pimozide | #30 | #202 | #83 | antipsychotic |

A distal myopathy and an infantile epileptic encephalopathy share no plausible therapy, so any drug in the top 100 of both is a property of the drug's node in the graph (degree, embedding geometry), not a prediction about either disease. These should be treated as a **blocklist / down-weighting set** for anything consumed from Engine E — easy to compute automatically by scoring a panel of unrelated diseases and flagging drugs that are top-k across all of them. The identical-score block of 11β-HSD1 compounds in every off-label list is the extreme case: nine ChEMBL entries with the same neighborhood collapsing to the same embedding.

## 4. Two runs side by side

| | CDKL5 → allopurinol | ADSS1 → metformin |
|---|---|---|
| graph coverage of the disease | fragmented (gene-less named node; 87-way merged DEE node; cancer noise) | clean (one node, gene edge present, 2-way merge) |
| pre-existing drug edges | none on the specific node | none |
| mechanistic lead rank | #7,077 (bottom 11%) | #7,408 (bottom 7%) |
| lead's score vs median | −3.0 vs −0.4 | −3.7 vs −0.4 |
| symptomatic prior quality | good (ASMs top-200) | good (Pompe ERT, DMD drugs, steroids top-100) |
| correct safety signal | weak | strong (succinylcholine #4 contraindication) |
| direction errors | clozapine #1, ondansetron, methadone | penicillamine #3, tiopronin #1, statins ~#400 |
| promiscuous artifacts | histrelin, nafarelin, nilotinib, tretinoin, kinase-inhibitor wall | same four, plus 11β-HSD1 block |

The second run matters because it removes the "maybe CDKL5 was just a bad node" objection. ADSS1 is about as clean a rare-disease node as PrimeKG offers, and the mechanistic lead still lands in the bottom decile. The miss is structural, not a coverage accident.

## 5. What this changes in the architecture

Nothing in the design needs reversing; two things get sharper.

- **Engine E's role is now defined by evidence, not assumption:** symptomatic baseline + safety/contraindication signal, tier-4 (computational prediction), with a mandatory promiscuity filter and a mandatory direction check against adverse-event data before anything reaches the ranking layer. It should never be the engine that *proposes* a mechanistic candidate; it is the engine that says "and here is what the formulary already offers for this phenotype."
- **Engines C and F are where the mechanistic leads live.** Both validation cases were ultimately solved by a specific paper (Khanal 2024 for CDKL2; Cheng 2022 for ADSS2) that no database encodes as an edge. The literature-mining engine with structured, cited extraction — and the pathway engine that would link ADSS1 to AMPD1/ribose and CDKL5 to NMDAR — are the highest-leverage things to build after the paralog engine itself.

## 6. Suggested next steps

1. **File both runs as validation-set entries #1 and #2.** Input (gene + node ID + merge status), known answer, Engine E percentile, verdict. This is the start of the labeled set the architecture doc says we can't rank honestly without.
2. **Build the promiscuity filter now; it's cheap.** Score 20–30 deliberately unrelated diseases with the same script, compute each drug's median rank, and persist a "universal top-k" list. Apply it as a down-weight to any Engine E output. One afternoon of work; removes the most embarrassing artifacts permanently.
3. **Build the direction check.** For any Engine E top-50 candidate, query SIDER / FAERS / DrugCentral adverse events for the disease's core phenotypes (seizure, myopathy, …). A drug whose adverse-event profile matches the disease phenotype gets flagged as a probable direction error. This is the first concrete Skeptic rule.
4. **Pull GraphMask explanation paths** for metformin (why so low) and for penicillamine/statins (confirm the path runs through adverse-event edges). Needs the separate graphmask checkpoint; makes the direction-error argument airtight for the Jainu/Pranav slide.
5. **Run a positive-control disease** where PrimeKG *does* have the answer — e.g. Pompe disease → alglucosidase alfa, or Duchenne → deflazacort, with the known edge masked — to measure Engine E's ceiling when the signal is in the graph. Without this we can't tell "TxGNN is weak" from "TxGNN is fine but our cases are out of distribution."
6. **Repeat on a refreshed graph.** Every Cure's MATRIX merge (ROBOKOP + RTX-KG2 + SPOKE + PrimeKG + EmBiology) is newer and broader; publishes drug×disease scores. Same two queries, compare percentiles. If metformin and allopurinol move, the graph was the bottleneck; if they don't, the method is.
7. **Prototype Engine F on these two cases first.** A retrieval agent that, given gene + paralog, searches PubMed/Europe PMC for "<paralog> AND (upregulat* OR expression) AND <drug class>" and returns cited Evidence Records — then check whether it finds Cheng 2022 and Khanal 2024 unprompted. That is the real test of whether the mechanistic gap is closable with literature.
8. **For the ADSS1 Foundation specifically:** the run surfaces two clinically reasonable, non-mechanistic questions worth asking the family's neuromuscular team — has a corticosteroid trial been considered (prednisone/deflazacort class ranked high on phenotype grounds), and is succinylcholine on the patient's anesthesia-avoid list (it should be for any myopathy).
