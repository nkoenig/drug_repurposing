//! Layer 3 — Adversarial Verification, Four-Slot Contract Assembly & DrugMechDB Paths (`ARCHITECTURE.md` §5 & §6).
//!
//! Takes the output of Layer 1 ([`Layer1Report`]) and Layer 2 ([`Layer2Report`])
//! and applies the five adversarial rules from `ARCHITECTURE.md` §5:
//! 1. **Isoform identity resolution ([`isoform`]):** Every compound->target claim
//!    must pin the specific paralog isoform by stable accession or verified
//!    antibody immunogen (`D-008`, `D-014`). Unresolved pre-rename alias hits
//!    are blocked from Slot 2.
//! 2. **Direction & phenotype safety check ([`direction`]):** Queries OpenFDA
//!    SPL drug labels (`boxed_warning`, `contraindications`, `warnings`),
//!    OnSIDES label extractions, and PubTator 3 `CAUSE` edges to verify that the
//!    compound does not *cause* the disease phenotype (catching `Clozapine` for
//!    epilepsy and `Penicillamine` for myopathy), and carries forward Layer 1c's
//!    target upregulation ceiling.
//! 3. **Tissue / context plausibility ([`tissue`]):** Enforces `OQ-1` —
//!    cancer-cell-line-only L1000 hits (`tissue_matched == false`) and
//!    non-target-tissue measurements are withheld on Slot 3 (`TissueContext`)
//!    and routed to the `ProposedScreen` shortlist.
//! 4. **Counter-evidence search ([`counter_evidence`]):** Surfaces opposing
//!    PubTator directional edges and primary-literature mechanistic
//!    counter-evidence (e.g. Sekine et al. 2023 `PMID:36642191` on standalone
//!    `Oxypurinol` vs. `Allopurinol`).
//! 5. **Source-type tagging ([`counter_evidence::SourceType`]):** Explicitly
//!    tags every slot's provenance (`PeerReviewed`, `RegulatoryLabel`,
//!    `CuratedDatabase`, `ComputationalPrediction`, `ExpertCorrespondence`).
//!
//! Only candidates that pass [`CandidateBuilder::build()`] with all four slots
//! populated and whose Slot 4 verdict passed are emitted as
//! [`VerifiedCandidate`]s with a **DrugMechDB** mechanism path. All other
//! compounds are recorded as [`WithheldCandidate`]s with their exact
//! [`BuildError`] and the state of all four slots — `Unfilled`, `Filled`, or
//! `FilledButFailed` (`D-037`), because a check that ran and failed blocks the
//! slot just as firmly as one nothing ever filled, and used to be reported as
//! a fill.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod counter_evidence;
pub mod direction;
pub mod exposure;
pub mod isoform;
pub mod tissue;

use counter_evidence::{
    CounterEvidenceReport, SupportingMeasurement, TaggedSource, evaluate_counter_evidence,
    tag_candidate_sources,
};
use direction::{
    DirectionError, OnSidesLibrary, derive_phenotype_hazard_keywords, run_direction_check,
};
use dr_core::candidate::{
    Candidate, CandidateBuilder, SafetyVerdict, Slot, SlotFailure, SlotReport, WithheldSafety,
};
use dr_core::compound::CompoundRef;
use dr_core::evidence::Direction;
use dr_core::gene::GeneRef;
use dr_core::outcome::{
    DoseBasis, OutcomeContext, OutcomeLists, OutcomeRecord, Proposal, RecordDetail, TissueSource,
};
#[cfg(test)]
use dr_core::outcome::{GapType, OutcomeList};
use dr_core::provenance::Provenance;
use dr_core::transfer::{TransferDecision, TransferPolicy};
use dr_layer1::{
    CaseInput, CeilingAssessment, Layer1Error, Layer1Inputs, Layer1Report, Layer1Verdict,
};
use dr_layer2::extract::ExtractionRoute;
use dr_layer2::literature::CounterLiterature;
use dr_layer2::replication::TissueReplication;
use dr_layer2::signature::{EffectEvidence, ProposedScreen, SignatureSourceKind, TransferLead};
use dr_layer2::transfer::TransferEvidence;
use dr_layer2::{Layer2Config, Layer2Error, Layer2Report};
use dr_sources::Fetcher;
use dr_sources::ema::EmaLookup;
use dr_sources::l1000_cells::CellLines;
use isoform::{IsoformResolution, verify_literature_isoform, verify_signature_isoform};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use tissue::evaluate_tissue_context;

#[derive(Debug, thiserror::Error)]
pub enum Layer3Error {
    #[error("Layer 1 error: {0}")]
    Layer1(#[from] Layer1Error),
    #[error("Layer 2 error: {0}")]
    Layer2(#[from] Layer2Error),
    #[error("Direction check error: {0}")]
    Direction(#[from] DirectionError),
}

/// One node in a DrugMechDB-style mechanism graph (`ARCHITECTURE.md` §6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrugMechNode {
    pub id: String,
    pub name: String,
    pub node_type: String,
}

/// One directed edge in a DrugMechDB-style mechanism graph (`ARCHITECTURE.md` §6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrugMechEdge {
    pub source_id: String,
    pub target_id: String,
    pub predicate: String,
    pub provenance_citation: String,
}

/// DrugMechDB mechanism path (`Compound -> TargetParalog -> DiseaseGeneDeficit -> TargetTissue -> Phenotype`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrugMechPath {
    pub path_id: String,
    pub summary_chain: String,
    pub nodes: Vec<DrugMechNode>,
    pub edges: Vec<DrugMechEdge>,
}

/// A four-slot-complete [`Candidate`] emitted by Layer 3 (`ARCHITECTURE.md` §6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifiedCandidate {
    pub candidate: Candidate,
    pub source_engine: String,
    pub isoform_resolution: IsoformResolution,
    pub mechanism_path: DrugMechPath,
    pub counter_evidence: CounterEvidenceReport,
    pub source_tags: Vec<TaggedSource>,
    pub rests_on_inference: bool,
}

/// Audit record for a candidate that Layer 3 withheld or rejected (`ARCHITECTURE.md` §5 & §6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WithheldCandidate {
    pub compound: String,
    /// The resolved identity and regulatory standing (`D-036`). Carried on the
    /// withheld record because "this is not an approved drug" is a finding
    /// about the candidate, and the previous bare `compound` string could not
    /// express it.
    pub compound_ref: CompoundRef,
    pub target: GeneRef,
    pub source_engine: String,
    pub build_error: String,
    /// The state of all four slots (`D-037`). Replaces `missing_slots`, which
    /// listed only the empty ones, and `direction_check_passed`, which was
    /// `unwrap_or(true)` on an absent verdict and so reported a pass for the
    /// one case `D-034` existed to catch.
    pub slots: SlotReport,
    /// What the safety pass recorded for this pair (`D-076`), from the same
    /// builder that produced `slots`. Defaults to
    /// [`WithheldSafety::NotRecorded`] -- "no verdict is carried here" --
    /// which is what a report written before this field says, and what a
    /// candidate no pass reached says.
    #[serde(default)]
    pub safety: WithheldSafety,
    pub isoform_resolution: IsoformResolution,
    pub rationale: String,
    pub counter_evidence: CounterEvidenceReport,
}

impl WithheldCandidate {
    /// One line saying what Slot 4's state rests on.
    ///
    /// It takes both fields, which is why it lives here rather than on
    /// [`WithheldSafety`]: the reading says what the pass found, and
    /// `slots.safety_direction` says whether a pass happened at all, so
    /// "nothing is carried" means different things depending on it (`D-076`).
    pub fn safety_summary(&self) -> String {
        match &self.safety {
            WithheldSafety::Evaluated { risk, .. } => format!("risk {risk:?}"),
            WithheldSafety::NotRecorded if self.slots.safety_direction.is_unfilled() => {
                "no verdict for this pair, so slot 4 fails closed (`D-020`)".to_string()
            }
            WithheldSafety::NotRecorded => {
                "not carried by this report, which predates `D-076`".to_string()
            }
        }
    }
}

/// Full Layer 3 verification report for a case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer3Report {
    pub case: CaseInput,
    pub disease_gene: GeneRef,
    pub hazard_keywords: Vec<String>,
    pub emitted_candidates: Vec<VerifiedCandidate>,
    pub withheld_candidates: Vec<WithheldCandidate>,
    pub proposed_screens: Vec<ProposedScreen>,
    /// How many targets Layer 1 ranked. Zero means Layer 1 itself abstained.
    ///
    /// Carried so that a report is a self-contained account of its own run
    /// (`D-031`). Without it, "no usable paralog" and "a paralog was found and
    /// nothing could be offered for it" both arrive as an empty candidate
    /// list, and the benchmark reported them as the same single bit of
    /// `abstained: true`. Deliberately **not** `#[serde(default)]`: a default
    /// of 0 would silently reclassify an older report as "Layer 1 abstained".
    pub layer1_targets: usize,
    /// How many of those targets Layer 2 actually ran its engines for, capped
    /// by `Layer2Config::max_targets`.
    pub targets_examined: usize,
    /// What the run's literature survey found, and the disease-model route's
    /// candidates and leads (`D-084`). `NotRun` on a run that made no survey
    /// and on a report written before this field, which is true of both.
    /// Filled by `dr_run::run_case`; the three layers never read it.
    #[serde(default)]
    pub literature: dr_core::disease_model::LiteratureEvidence,
    /// Every record sorted into the four outcome lists (`D-086`): reachable,
    /// delivery gap, unresolved, rejected. Nothing is left out of them, and
    /// approval and safety are labels on a record, not a reason to drop it.
    /// `NotSorted` on a report written before the lists existed.
    #[serde(default)]
    pub outcomes: OutcomeLists,
}

/// Construct a DrugMechDB-shaped mechanism path for an emitted four-slot [`Candidate`].
pub fn build_drugmech_path(
    case: &CaseInput,
    disease_gene: &GeneRef,
    candidate: &Candidate,
) -> DrugMechPath {
    let comp_name = candidate.compound();
    let target = candidate.target();
    let eff = candidate.compound_to_target();
    let tissue_str = if case.target_tissues.is_empty() {
        "TargetTissue".to_string()
    } else {
        case.target_tissues.join("/")
    };

    let nodes = vec![
        DrugMechNode {
            id: format!("DRUG:{comp_name}"),
            name: comp_name.to_string(),
            node_type: "ChemicalSubstance".into(),
        },
        DrugMechNode {
            id: target.accession().to_string(),
            name: target.symbol().to_string(),
            node_type: "Protein".into(),
        },
        DrugMechNode {
            id: disease_gene.accession().to_string(),
            name: disease_gene.symbol().to_string(),
            node_type: "GeneLossOfFunction".into(),
        },
        DrugMechNode {
            id: format!("UBERON:{tissue_str}"),
            name: tissue_str.clone(),
            node_type: "GrossAnatomicalStructure".into(),
        },
        DrugMechNode {
            id: case
                .disease_id
                .clone()
                .unwrap_or_else(|| format!("DISEASE:{}", case.case_id)),
            name: case.disease_name.clone(),
            node_type: "DiseaseOrPhenotypicFeature".into(),
        },
    ];

    let pred = match eff.direction() {
        Direction::Up => "positively_regulates_expression",
        Direction::Down => "negatively_regulates_expression",
    };

    let edges = vec![
        DrugMechEdge {
            source_id: format!("DRUG:{comp_name}"),
            target_id: target.accession().to_string(),
            predicate: format!(
                "{pred} ({:.2}x, log2FC={:+.2})",
                eff.fold_change(),
                eff.log2_fold_change()
            ),
            provenance_citation: eff.provenance().citation(),
        },
        DrugMechEdge {
            source_id: target.accession().to_string(),
            target_id: disease_gene.accession().to_string(),
            predicate: "compensates_paralog_loss_of_function".into(),
            provenance_citation: candidate.target_justification().provenance.citation(),
        },
        DrugMechEdge {
            source_id: target.accession().to_string(),
            target_id: format!("UBERON:{tissue_str}"),
            predicate: "expressed_and_engaged_in".into(),
            provenance_citation: candidate.tissue_context().provenance.citation(),
        },
        DrugMechEdge {
            source_id: format!("UBERON:{tissue_str}"),
            target_id: case
                .disease_id
                .clone()
                .unwrap_or_else(|| format!("DISEASE:{}", case.case_id)),
            predicate: "ameliorates_phenotype_in".into(),
            provenance_citation: candidate
                .safety()
                .supporting
                .first()
                .map(|e| e.provenance.citation())
                .unwrap_or_else(|| "SafetyVerdict".into()),
        },
    ];

    let summary_chain = format!(
        "{} --[{} {:.2}x]--> {} [{}] --[compensates LoF]--> {} [{}] --[in {}]--> {}",
        comp_name,
        pred,
        eff.fold_change(),
        target.symbol(),
        target.accession(),
        disease_gene.symbol(),
        disease_gene.accession(),
        tissue_str,
        case.disease_name
    );

    DrugMechPath {
        path_id: format!(
            "drugmech-{}-{}-{}",
            case.case_id,
            target.symbol(),
            comp_name
        )
        .to_ascii_lowercase()
        .replace(' ', "-"),
        summary_chain,
        nodes,
        edges,
    }
}

/// Resolve a compound name against the pre-resolved identity map.
///
/// A name with no entry resolves to [`CompoundRef::unresolved`], which cannot
/// be emitted (`OQ-15`). That is the correct reading: the map is populated from
/// OpenFDA SPL labels fetched for the Slot 4 check, so a missing entry means no
/// drug record came back for that name. Screening-library identifiers
/// (`BRD-A32241587`), tool compounds, metabolites and dietary supplements all
/// land here, and so does a drug approved outside the US.
/// How many Engine K (TxGNN) predictions Layer 3 audits.
///
/// Named once because two sites must agree on it: the loop that asks for a
/// direction check and the loop that writes the audit record. If they ever
/// disagreed, `safety_map.get()` would miss and the record would say "no
/// verdict for this pair" about a pair nobody asked about -- `D-020`'s shape,
/// stated as a finding. Rank 4's absence from the withheld list is a property
/// of this number, which is the same thing `D-077` says about a name list.
const KG_PREDICTIONS_AUDITED: usize = 3;

fn resolve_compound(map: &BTreeMap<String, CompoundRef>, name: &str) -> CompoundRef {
    map.get(&name.to_ascii_uppercase())
        .cloned()
        .unwrap_or_else(|| CompoundRef::unresolved(name))
}

/// Pure, deterministic Layer 3 verification pass over [`Layer1Report`], [`Layer2Report`],
/// a pre-resolved map of `(compound_upper, target_symbol) -> SafetyVerdict`, and a
/// pre-resolved map of `compound_upper -> CompoundRef` (`D-036`).
///
/// The compound map is keyed by name alone because identity does not depend on
/// the target, and it is a *required* argument rather than an `Option` for the
/// reason `D-028` records: an input that can be defaulted away gets defaulted
/// away silently.
/// Direct-screen measurements of `compound` moving this target in the route's
/// direction. They count as support in the majority rule (`D-065`) for every
/// engine's candidate of that compound, since the rule weighs the evidence
/// about the pair and not the engine that found it.
fn direct_measurements(
    tr: &dr_layer2::TargetCompoundReport,
    compound: &str,
) -> Vec<SupportingMeasurement> {
    supporting_measurements(&tr.signature_report.hits, compound, tr.direction)
}

/// One support per source: the rows of one file are one experiment's word,
/// not several independent ones. Each says which source it is, so a
/// candidate that survives on a user's file still on trial shows that.
fn supporting_measurements(
    hits: &[dr_layer2::signature::SignatureCompoundHit],
    compound: &str,
    direction: Direction,
) -> Vec<SupportingMeasurement> {
    let mut sources = Vec::new();
    hits.iter()
        .filter(|h| {
            h.source_kind == SignatureSourceKind::DirectCellScreen
                && h.compound.eq_ignore_ascii_case(compound)
        })
        .filter_map(|h| match &h.effect {
            EffectEvidence::Quantified(e) if e.direction() == direction => {
                let source = match e.provenance() {
                    Provenance::Primary { pmid, .. } => pmid.to_string(),
                    Provenance::Database { source, .. } => match source {
                        dr_core::provenance::DbSource::Other(name) => name.clone(),
                        other => format!("{other:?}"),
                    },
                    other => other.citation(),
                };
                if sources.contains(&source) {
                    return None;
                }
                let mut label = format!("{:.2}x in {}", e.fold_change(), h.cell_line_or_model);
                if !h.cell_line_or_model.contains(&source) {
                    label.push_str(&format!(", from {source}"));
                }
                sources.push(source);
                Some(SupportingMeasurement { label })
            }
            _ => None,
        })
        .collect()
}

/// Engine S's Slot 3 for `compound` on this target, for a candidate from
/// another engine (`D-067`). A fill measured in the case's tissue is
/// preferred to a transfer, and a heavier transfer to a lighter one.
fn pair_slot3_from_signatures(
    tr: &dr_layer2::TargetCompoundReport,
    compound: &str,
    target_tissues: &[String],
) -> Option<tissue::TissueEvaluation> {
    let evals: Vec<tissue::TissueEvaluation> = tr
        .signature_report
        .hits
        .iter()
        .filter(|h| h.compound.eq_ignore_ascii_case(compound))
        .map(|h| {
            evaluate_tissue_context(
                &h.compound,
                &tr.target,
                h.effect.context(),
                h.effect.provenance(),
                Some(h.source_kind),
                h.tissue_matched,
                &h.tissue_replication,
                &h.transfer,
                target_tissues,
            )
        })
        .filter(|e| e.slot3_evidence.is_some())
        .collect();
    let weight = |e: &tissue::TissueEvaluation| {
        e.transferred
            .as_ref()
            .map_or(f64::INFINITY, |t| t.transfer.weight)
    };
    evals
        .into_iter()
        .max_by(|a, b| weight(a).total_cmp(&weight(b)))
}

pub fn verify_case(
    l1: &Layer1Report,
    l2: &Layer2Report,
    safety_map: &BTreeMap<(String, String), SafetyVerdict>,
    compound_map: &BTreeMap<String, CompoundRef>,
    // Required: whether a tumour-line transfer may fill Slot 3 is the team's
    // threshold (`D-058` step 5), and a default would choose it for them.
    transfer: &TransferPolicy,
    // Required: "the run did not look up blood levels" is a state, and a
    // default would choose it silently (`D-028`, `D-087`).
    peaks: &exposure::LabelPeaks,
) -> Layer3Report {
    let hazard_keywords = derive_phenotype_hazard_keywords(&l1.case);
    let mut emitted_candidates = Vec::new();
    let mut withheld_candidates = Vec::new();
    let mut outcome_records: Vec<OutcomeRecord> = Vec::new();
    // Pairs a direct measurement moved against the route (`D-086`).
    let mut against: Vec<(String, GeneRef)> = Vec::new();
    let mut proposed_screens = Vec::new();
    let mut seen_emitted: BTreeSet<(String, String)> = BTreeSet::new();

    for tr in &l2.target_reports {
        let mut leads: Vec<TransferLead> = Vec::new();

        // 1. Evaluate Engine S hits first (includes direct tissue-matched cell screens
        // like Rarebase NGN2 neurons and cancer-line SigCom LINCS L1000 hits).
        for sh in &tr.signature_report.hits {
            let iso = verify_signature_isoform(sh, &tr.target);
            let counter = evaluate_counter_evidence(
                &sh.compound,
                tr.target.symbol(),
                tr.direction,
                &tr.counter_literature,
                &direct_measurements(tr, &sh.compound),
            );
            let safety = safety_map.get(&(
                sh.compound.to_ascii_uppercase(),
                tr.target.symbol().to_string(),
            ));
            let tissue_eval = evaluate_tissue_context(
                &sh.compound,
                &tr.target,
                sh.effect.context(),
                sh.effect.provenance(),
                Some(sh.source_kind),
                sh.tissue_matched,
                &sh.tissue_replication,
                &sh.transfer,
                &l1.case.target_tissues,
            );

            let compound_ref = resolve_compound(compound_map, &sh.compound);
            let mut builder = CandidateBuilder::new(compound_ref.clone(), tr.target.clone());
            if let Some(s1) = &tr.slot1_justification {
                builder = builder.target_justification(s1.clone());
            }
            // `D-033`: only a quantified effect fills Slot 2. A hit carrying a
            // direction and a rank statistic leaves it unfilled, which blocks
            // emission by invariant 1 rather than lowering a score.
            if iso.is_resolved()
                && let Some(eff) = sh.effect.quantified()
            {
                builder = builder.compound_to_target(eff.clone());
            }
            // `D-062`: a contradiction is Slot 2's own failure, so the tally
            // counts it instead of reading it as an unfilled slot.
            if counter.has_contradiction() {
                builder = builder.contradicted_by_literature();
            }
            match (tissue_eval.slot3_evidence.clone(), &tissue_eval.transferred) {
                (Some(s3), Some(t)) => {
                    builder = builder.tissue_context_transferred(s3, t.clone(), transfer);
                    let decision = transfer.decide(t.transfer.weight);
                    if decision != TransferDecision::Admitted && compound_ref.is_emittable() {
                        leads.push(TransferLead {
                            compound: sh.compound.clone(),
                            transferred: t.clone(),
                            decision,
                        });
                    }
                }
                (Some(s3), None) => builder = builder.tissue_context(s3),
                (None, _) => {}
            }
            if let Some(s4) = safety.cloned() {
                builder = builder.safety(s4);
            }

            let slots = builder.slot_report();
            let safety_reading = builder.withheld_safety();
            let sorted = builder.outcome(OutcomeContext {
                // A stated dose is an experiment's dose. `exposure` below is
                // what links it to a dose on the drug's label (`D-087`).
                dose_basis: if sh.dose.is_some() {
                    DoseBasis::Screening
                } else {
                    DoseBasis::Unspecified
                },
                exposure: match sh.effect.quantified() {
                    Some(_) => peaks.exposure_for(&sh.compound, sh.dose.as_deref()),
                    None => peaks.exposure_without_a_dose(false),
                },
                tissue_source: TissueSource::EffectsOwnSystem,
                proposal: Proposal::OnTarget,
            });

            match builder.build() {
                Ok(cand) => {
                    let key = (
                        cand.compound().name().to_ascii_uppercase(),
                        cand.target().symbol().to_string(),
                    );
                    if seen_emitted.insert(key) {
                        let mech = build_drugmech_path(&l1.case, &l1.disease_gene, &cand);
                        let tags = tag_candidate_sources(
                            cand.target_justification(),
                            cand.compound_to_target().provenance(),
                            cand.tissue_context(),
                            &cand.safety().supporting,
                        );
                        let rests = cand.rests_on_inference();
                        outcome_records.extend(sorted.clone().map(|outcome| OutcomeRecord {
                            compound: cand.compound().clone(),
                            target: cand.target().clone(),
                            source_engine: format!("Engine S ({:?})", sh.source_kind),
                            outcome,
                            detail: RecordDetail::Emitted {
                                index: emitted_candidates.len(),
                            },
                        }));
                        emitted_candidates.push(VerifiedCandidate {
                            candidate: cand,
                            source_engine: format!("Engine S ({:?})", sh.source_kind),
                            isoform_resolution: iso,
                            mechanism_path: mech,
                            counter_evidence: counter,
                            source_tags: tags,
                            rests_on_inference: rests,
                        });
                    } else {
                        // The pair already has a record from other evidence.
                        // This one is still sorted: nothing is left out
                        // (`D-086`).
                        outcome_records.extend(sorted.clone().map(|outcome| OutcomeRecord {
                            compound: cand.compound().clone(),
                            target: cand.target().clone(),
                            source_engine: format!("Engine S ({:?})", sh.source_kind),
                            outcome,
                            detail: RecordDetail::NotCarried,
                        }));
                    }
                }
                Err(err) => {
                    outcome_records.extend(sorted.clone().map(|outcome| OutcomeRecord {
                        compound: compound_ref.clone(),
                        target: tr.target.clone(),
                        source_engine: format!("Engine S ({:?})", sh.source_kind),
                        outcome,
                        detail: RecordDetail::Withheld {
                            index: withheld_candidates.len(),
                        },
                    }));
                    withheld_candidates.push(WithheldCandidate {
                        compound: sh.compound.clone(),
                        compound_ref: compound_ref.clone(),
                        target: tr.target.clone(),
                        source_engine: format!("Engine S ({:?})", sh.source_kind),
                        build_error: err.to_string(),
                        slots,
                        safety: safety_reading,
                        isoform_resolution: iso,
                        rationale: tissue_eval.rationale,
                        counter_evidence: counter,
                    });
                }
            }
        }

        // 1b. Screen rows that measured the target moving against the route.
        // Each is sorted, as rejected, and carries no four-slot record: it
        // was never a candidate (`D-086`).
        for sh in &tr.signature_report.opposing_measurements {
            let Some(eff) = sh.effect.quantified() else {
                continue;
            };
            let tissue_eval = evaluate_tissue_context(
                &sh.compound,
                &tr.target,
                sh.effect.context(),
                sh.effect.provenance(),
                Some(sh.source_kind),
                sh.tissue_matched,
                &sh.tissue_replication,
                &sh.transfer,
                &l1.case.target_tissues,
            );
            let compound_ref = resolve_compound(compound_map, &sh.compound);
            let mut builder = CandidateBuilder::new(compound_ref.clone(), tr.target.clone());
            // The same isoform rule a supporting row passes before its
            // amount counts.
            if verify_signature_isoform(sh, &tr.target).is_resolved() {
                builder = builder.compound_to_target(eff.clone());
            }
            if let Some(s1) = &tr.slot1_justification {
                builder = builder.target_justification(s1.clone());
            }
            if let (Some(s3), None) = (tissue_eval.slot3_evidence, &tissue_eval.transferred) {
                builder = builder.tissue_context(s3);
            }
            if let Some(s4) = safety_map.get(&(
                sh.compound.to_ascii_uppercase(),
                tr.target.symbol().to_string(),
            )) {
                builder = builder.safety(s4.clone());
            }
            let sorted = builder.outcome(OutcomeContext {
                dose_basis: if sh.dose.is_some() {
                    DoseBasis::Screening
                } else {
                    DoseBasis::Unspecified
                },
                exposure: peaks.exposure_for(&sh.compound, sh.dose.as_deref()),
                tissue_source: TissueSource::EffectsOwnSystem,
                proposal: Proposal::MeasuredAgainstRoute {
                    route: tr.direction,
                },
            });
            if sorted
                .as_ref()
                .is_some_and(|o| o.list == dr_core::outcome::OutcomeList::Rejected)
            {
                against.push((compound_ref.identity_key(), tr.target.clone()));
            }
            outcome_records.extend(sorted.map(|outcome| OutcomeRecord {
                compound: compound_ref,
                target: tr.target.clone(),
                source_engine: format!("Engine S ({:?})", sh.source_kind),
                outcome,
                detail: RecordDetail::NotCarried,
            }));
        }

        // 2. Evaluate Engine L literature hits.
        for lh in &tr.literature_hits {
            let iso = verify_literature_isoform(lh);
            let counter = evaluate_counter_evidence(
                &lh.compound,
                tr.target.symbol(),
                tr.direction,
                &tr.counter_literature,
                &direct_measurements(tr, &lh.compound),
            );
            let safety = safety_map.get(&(
                lh.compound.to_ascii_uppercase(),
                tr.target.symbol().to_string(),
            ));

            let compound_ref = resolve_compound(compound_map, &lh.compound);
            let mut builder = CandidateBuilder::new(compound_ref.clone(), tr.target.clone());
            if let Some(s1) = &tr.slot1_justification {
                builder = builder.target_justification(s1.clone());
            }

            let mut rationale;
            let mut tissue_source = TissueSource::EffectsOwnSystem;
            if !iso.is_resolved() {
                rationale = format!(
                    "Withheld on Slot 2 (CompoundToTarget): unresolved isoform identity ({})",
                    iso.summary()
                );
            } else {
                let own = lh.measured_effect.as_ref().map(|eff| {
                    evaluate_tissue_context(
                        &lh.compound,
                        &tr.target,
                        eff.context(),
                        eff.provenance(),
                        None,
                        false,
                        &TissueReplication::NotApplicable,
                        &TransferEvidence::NotApplicable,
                        &l1.case.target_tissues,
                    )
                });
                // Slot 3 is a question about the pair, so when the paper's
                // own system does not answer it, Engine S's evidence for the
                // same drug on the same target may (`D-067`), as `D-065`
                // already weighs a screen's support for any engine's
                // candidate of that drug.
                let tissue_eval = match own {
                    Some(e) if e.slot3_evidence.is_some() => Some(e),
                    own => {
                        match pair_slot3_from_signatures(tr, &lh.compound, &l1.case.target_tissues)
                        {
                            Some(pair) => {
                                tissue_source = TissueSource::AnotherExperiment;
                                Some(pair)
                            }
                            None => own,
                        }
                    }
                };
                if let Some(eff) = &lh.measured_effect {
                    builder = builder.compound_to_target(eff.clone());
                    rationale = tissue_eval
                        .as_ref()
                        .map(|e| e.rationale.clone())
                        .unwrap_or_default();
                } else {
                    rationale = format!(
                        "Withheld on Slot 2 (CompoundToTarget): PubTator 3 relation {:?} on {} has {} paper(s) but no extracted quantitative fold-change / effect size.",
                        lh.relation_type,
                        lh.matched_gene_symbol,
                        lh.papers.len()
                    );
                }
                match tissue_eval.and_then(|e| e.slot3_evidence.map(|s3| (s3, e.transferred))) {
                    Some((s3, Some(t))) => {
                        builder = builder.tissue_context_transferred(s3, t.clone(), transfer);
                        let decision = transfer.decide(t.transfer.weight);
                        if decision != TransferDecision::Admitted && compound_ref.is_emittable() {
                            leads.push(TransferLead {
                                compound: lh.compound.clone(),
                                transferred: t,
                                decision,
                            });
                        }
                    }
                    Some((s3, None)) => builder = builder.tissue_context(s3),
                    None => {}
                }
            }

            if counter.has_contradiction() {
                builder = builder.contradicted_by_literature();
                if iso.is_resolved() {
                    rationale = format!(
                        "Withheld on Slot 2 (CompoundToTarget): {}",
                        SlotFailure::ContradictedByLiterature
                    );
                }
            }

            if let Some(s4) = safety.cloned() {
                // The reason must be a flag that actually blocked (`D-042`).
                // Reading this list positionally made clozapine's report
                // explain its failure with the one match that had been
                // explicitly discounted.
                if let Some(reason) = s4.failure_reason() {
                    rationale = reason;
                }
                builder = builder.safety(s4);
            }

            let slots = builder.slot_report();
            let safety_reading = builder.withheld_safety();
            // An article's condition is free text, so its dose is not read.
            let sorted = builder.outcome(OutcomeContext {
                dose_basis: DoseBasis::Unspecified,
                exposure: peaks.exposure_without_a_dose(!slots.compound_to_target.is_unfilled()),
                tissue_source,
                proposal: Proposal::OnTarget,
            });

            match builder.build() {
                Ok(cand) => {
                    let key = (
                        cand.compound().name().to_ascii_uppercase(),
                        cand.target().symbol().to_string(),
                    );
                    if seen_emitted.insert(key) {
                        let mech = build_drugmech_path(&l1.case, &l1.disease_gene, &cand);
                        let tags = tag_candidate_sources(
                            cand.target_justification(),
                            cand.compound_to_target().provenance(),
                            cand.tissue_context(),
                            &cand.safety().supporting,
                        );
                        let rests = cand.rests_on_inference();
                        outcome_records.extend(sorted.clone().map(|outcome| OutcomeRecord {
                            compound: cand.compound().clone(),
                            target: cand.target().clone(),
                            source_engine: "Engine L (PubTator 3 + Primary Literature)".into(),
                            outcome,
                            detail: RecordDetail::Emitted {
                                index: emitted_candidates.len(),
                            },
                        }));
                        emitted_candidates.push(VerifiedCandidate {
                            candidate: cand,
                            source_engine: "Engine L (PubTator 3 + Primary Literature)".into(),
                            isoform_resolution: iso,
                            mechanism_path: mech,
                            counter_evidence: counter,
                            source_tags: tags,
                            rests_on_inference: rests,
                        });
                    } else {
                        // The pair already has a record from other evidence.
                        // This one is still sorted: nothing is left out
                        // (`D-086`).
                        outcome_records.extend(sorted.clone().map(|outcome| OutcomeRecord {
                            compound: cand.compound().clone(),
                            target: cand.target().clone(),
                            source_engine: "Engine L (PubTator 3 + Primary Literature)".into(),
                            outcome,
                            detail: RecordDetail::NotCarried,
                        }));
                    }
                }
                Err(err) => {
                    outcome_records.extend(sorted.clone().map(|outcome| OutcomeRecord {
                        compound: compound_ref.clone(),
                        target: tr.target.clone(),
                        source_engine: "Engine L (Literature)".into(),
                        outcome,
                        detail: RecordDetail::Withheld {
                            index: withheld_candidates.len(),
                        },
                    }));
                    withheld_candidates.push(WithheldCandidate {
                        compound: lh.compound.clone(),
                        compound_ref: compound_ref.clone(),
                        target: tr.target.clone(),
                        source_engine: "Engine L (Literature)".into(),
                        build_error: err.to_string(),
                        slots,
                        safety: safety_reading,
                        isoform_resolution: iso,
                        rationale,
                        counter_evidence: counter,
                    });
                }
            }
        }

        // `D-058`: a transfer below the threshold is a screen entry, not an
        // emission. One entry per drug and target, and none for a pair that
        // was emitted on other evidence.
        leads.retain(|l| {
            !seen_emitted.contains(&(
                l.compound.to_ascii_uppercase(),
                tr.target.symbol().to_string(),
            ))
        });
        leads.sort_by(|a, b| {
            a.compound
                .to_ascii_uppercase()
                .cmp(&b.compound.to_ascii_uppercase())
        });
        leads.dedup_by(|a, b| a.compound.eq_ignore_ascii_case(&b.compound));
        // The drugs worth putting in a screen are the approved ones this run
        // already considered for this target and could not emit, with the slots
        // that blocked each (`D-074`). Both halves are known only here: Engine
        // S has resolved no compound (invariant 7) and has seen none of the
        // other three slots. Filtered by accession and not by symbol
        // (invariant 3).
        let considered_here: Vec<(CompoundRef, Vec<Slot>)> = withheld_candidates
            .iter()
            .filter(|w| w.target.accession() == tr.target.accession())
            .map(|w| {
                (
                    w.compound_ref.clone(),
                    w.slots
                        .blocked()
                        .into_iter()
                        .map(|(slot, _)| slot)
                        .collect(),
                )
            })
            .collect();
        match (&tr.signature_report.proposed_screen, leads.is_empty()) {
            (Some(prop), _) => {
                let mut prop = prop.clone();
                prop.transfer_leads = leads;
                prop.assemble_shortlist(considered_here);
                proposed_screens.push(prop);
            }
            (None, false) => {
                let mut prop = ProposedScreen::for_transfer_leads(
                    tr.target.clone(),
                    tr.direction,
                    tr.target_class,
                    &l1.case.target_tissues,
                );
                prop.transfer_leads = leads;
                prop.assemble_shortlist(considered_here);
                proposed_screens.push(prop);
            }
            (None, true) => {}
        }
    }

    // 3. Audit **every** Engine P comparator that was not already emitted via a
    // paralog Slot-2 MeasuredEffect (`D-077`, closing `OQ-31`). This loop used
    // to run only for the names `OXYPURINOL` and `D-RIBOSE`: a compound
    // recognised by the shape of its name is what invariant 7 bans, and a
    // check skipped before any evidence is read leaves no trace, so every
    // other comparator's absence from the withheld list was a property of
    // that list and not of the evidence (`D-020`). Engine P fills no Slot 2 --
    // the builder here is given a target justification and a safety verdict
    // and nothing else -- so widening it can add withheld records and can
    // never add an emission.
    if let Some(pr) = &l2.pathway_report {
        for d in &pr.drug_candidates {
            let comp_upper = d.compound.to_ascii_uppercase();
            if seen_emitted.iter().any(|(c, _)| c == &comp_upper) {
                continue;
            }
            let counter = evaluate_counter_evidence(
                &d.compound,
                &d.pathway_node_symbol,
                Direction::Down,
                // Engine L never queries a pathway node's relations, so
                // this pair has no literature search; the report says so
                // rather than reading as a clean one (`D-061`).
                &CounterLiterature::NotSearched,
                &[],
            );
            let safety = safety_map.get(&(comp_upper.clone(), d.pathway_node_symbol.clone()));
            let compound_ref = resolve_compound(compound_map, &d.compound);
            let mut builder = CandidateBuilder::new(compound_ref.clone(), l1.disease_gene.clone())
                .target_justification(d.to_evidence(l1.disease_gene.symbol()));
            if let Some(s4) = safety.cloned() {
                builder = builder.safety(s4);
            }
            let slots = builder.slot_report();
            let safety_reading = builder.withheld_safety();
            let sorted = builder.outcome(OutcomeContext {
                dose_basis: DoseBasis::Unspecified,
                exposure: peaks.exposure_without_a_dose(false),
                tissue_source: TissueSource::EffectsOwnSystem,
                proposal: Proposal::PathwayNode {
                    node: d.pathway_node_symbol.clone(),
                },
            });
            if let Err(err) = builder.build() {
                let why = if let Some(first_ce) = counter.items.first() {
                    format!(
                        "Pathway comparator on {} ({}): withheld on Slot 2 (no paralog MeasuredEffect); counter-evidence: {}",
                        d.pathway_node_symbol, d.mechanism_of_action, first_ce.summary
                    )
                } else {
                    format!(
                        "Pathway comparator on {} ({}): bypasses {} via downstream pathway node rather than upregulating a compensating paralog (Slot 2 MeasuredEffect unfilled).",
                        d.pathway_node_symbol,
                        d.mechanism_of_action,
                        l1.disease_gene.symbol()
                    )
                };
                outcome_records.extend(sorted.clone().map(|outcome| OutcomeRecord {
                    compound: compound_ref.clone(),
                    target: l1.disease_gene.clone(),
                    source_engine: format!("Engine P (Pathway -> {})", d.pathway_node_symbol),
                    outcome,
                    detail: RecordDetail::Withheld {
                        index: withheld_candidates.len(),
                    },
                }));
                withheld_candidates.push(WithheldCandidate {
                    compound: d.compound.clone(),
                    compound_ref: compound_ref.clone(),
                    target: l1.disease_gene.clone(),
                    source_engine: format!("Engine P (Pathway -> {})", d.pathway_node_symbol),
                    build_error: err.to_string(),
                    slots,
                    safety: safety_reading,
                    isoform_resolution: IsoformResolution::Resolved {
                        accession: l1.disease_gene.accession().clone(),
                        symbol: d.pathway_node_symbol.clone(),
                        method: isoform::IsoformMethod::InlinePubTatorGeneAccession,
                        note: format!("Open Targets pathway node {}", d.pathway_node_ensembl),
                    },
                    rationale: why,
                    counter_evidence: counter,
                });
            }
        }
    }

    // 4. Audit top Engine K (TxGNN) predictions (e.g. Clozapine #1 on CDKL5, Penicillamine #3 on ADSS1)
    // through CandidateBuilder to prove that KG-only predictions are blocked by BOTH
    // Slot 2 (`CompoundToTarget` unfilled) and Slot 4 (`DirectionCheckFailed` when they cause the phenotype).
    if let Some(kg) = &l2.kg_prior_report {
        for row in kg.top_indications.iter().take(KG_PREDICTIONS_AUDITED) {
            let comp_upper = row.drug.to_ascii_uppercase();
            let safety = safety_map.get(&(comp_upper, l1.disease_gene.symbol().to_string()));
            let compound_ref = resolve_compound(compound_map, &row.drug);
            let mut builder = CandidateBuilder::new(compound_ref.clone(), l1.disease_gene.clone());
            if let Some(s4) = safety.cloned() {
                builder = builder.safety(s4);
            }
            let slots = builder.slot_report();
            let safety_reading = builder.withheld_safety();
            let sorted = builder.outcome(OutcomeContext {
                dose_basis: DoseBasis::Unspecified,
                exposure: peaks.exposure_without_a_dose(false),
                tissue_source: TissueSource::EffectsOwnSystem,
                proposal: Proposal::DiseasePrediction,
            });
            if let Err(err) = builder.build() {
                let dir_failed = slots.safety_direction.failure().is_some();
                let reason = if dir_failed
                    && let Some(s4) = safety
                    && let Some(why) = s4.failure_reason()
                {
                    format!(
                        "TxGNN rank #{} ({:.1}%ile): KG scores are structurally barred from filling Slot 2 (Invariant 1 / Scientific Honesty), AND direction check FAILED: {}",
                        row.rank, row.percentile, why
                    )
                } else {
                    format!(
                        "TxGNN rank #{} ({:.1}%ile): KG scores are structurally barred from filling Slot 2 (CompoundToTarget).",
                        row.rank, row.percentile
                    )
                };
                outcome_records.extend(sorted.clone().map(|outcome| OutcomeRecord {
                    compound: compound_ref.clone(),
                    target: l1.disease_gene.clone(),
                    source_engine: format!("Engine K (TxGNN rank #{})", row.rank),
                    outcome,
                    detail: RecordDetail::Withheld {
                        index: withheld_candidates.len(),
                    },
                }));
                withheld_candidates.push(WithheldCandidate {
                    compound: row.drug.clone(),
                    compound_ref: compound_ref.clone(),
                    target: l1.disease_gene.clone(),
                    source_engine: format!("Engine K (TxGNN rank #{})", row.rank),
                    build_error: err.to_string(),
                    slots,
                    safety: safety_reading,
                    isoform_resolution: IsoformResolution::Unresolved {
                        symbol_queried: l1.disease_gene.symbol().to_string(),
                        reason: "Knowledge-graph disease-node prediction carries no target gene or isoform".into(),
                    },
                    rationale: reason,
                    counter_evidence: CounterEvidenceReport::default(),
                });
            }
        }
    }

    // A record for a pair that a direct measurement also moved the wrong way
    // says so, so that it cannot be read without its rejections.
    for r in &mut outcome_records {
        if r.outcome.list != dr_core::outcome::OutcomeList::Rejected {
            r.outcome.labels.opposing_measurements = against
                .iter()
                .filter(|(compound, target)| {
                    *compound == r.compound.identity_key() && *target == r.target
                })
                .count();
        }
    }

    Layer3Report {
        case: l1.case.clone(),
        disease_gene: l1.disease_gene.clone(),
        hazard_keywords,
        emitted_candidates,
        withheld_candidates,
        proposed_screens,
        outcomes: OutcomeLists::Sorted {
            records: outcome_records,
        },
        literature: Default::default(),
        layer1_targets: match &l1.verdict {
            Layer1Verdict::Targets { candidates, .. } => candidates.len(),
            _ => 0,
        },
        targets_examined: l2.target_reports.len(),
    }
}

/// Run the full Layer 1 -> Layer 2 -> Layer 3 pipeline live for a [`CaseInput`].
///
/// `l1_inputs` and `route` are passed through unchanged, so a case scores the
/// same here as under `dr layer1 run` / `dr layer2 run` with the same flags
/// (`D-028`, `D-048`).
#[allow(clippy::too_many_arguments)]
pub async fn run_live_case(
    fetcher: &Fetcher,
    l2_inputs: dr_layer2::Layer2Inputs<'_>,
    case: &CaseInput,
    config: &Layer2Config,
    l1_inputs: Layer1Inputs<'_>,
    route: &ExtractionRoute<'_>,
    // Required rather than optional for `D-028`'s reason: an inner layer that
    // can default this away is how `--structures` and `--redundancy` came to
    // be silently ignored by three commands.
    ema: &EmaLookup<'_>,
    cell_lines: CellLines<'_>,
    transfer: &TransferPolicy,
    exposure: &exposure::ExposureRoute<'_>,
) -> Result<(Layer1Report, Layer2Report, Layer3Report), Layer3Error> {
    run_live_case_reporting(
        fetcher,
        l2_inputs,
        case,
        config,
        l1_inputs,
        route,
        ema,
        cell_lines,
        transfer,
        exposure,
        &mut |_| {},
    )
    .await
}

/// Which half of a live case run is under way, as [`run_live_case_reporting`]
/// announces it.
///
/// Two stages and not three because Layers 1 and 2 run as one call
/// (`dr_layer2::run_live_case`): a progress display that claimed a Layer 1
/// boundary would be reporting one this code cannot see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStage {
    /// Layer 1 target selection and Layer 2 compound selection.
    SelectingTargetsAndCompounds,
    /// Layer 3: identity, direction, tissue and counter-evidence checks.
    Verifying,
    /// Surveying the literature on the case's gene (`D-084`). Announced by
    /// `dr_run::run_case`, after the three layers.
    SurveyingLiterature,
}

/// [`run_live_case`], announcing each stage as it begins.
///
/// The one composition of the three layers; [`run_live_case`] is this with a
/// callback that does nothing, so a caller that shows progress cannot run a
/// different pipeline from one that does not.
#[allow(clippy::too_many_arguments)]
pub async fn run_live_case_reporting(
    fetcher: &Fetcher,
    l2_inputs: dr_layer2::Layer2Inputs<'_>,
    case: &CaseInput,
    config: &Layer2Config,
    l1_inputs: Layer1Inputs<'_>,
    route: &ExtractionRoute<'_>,
    ema: &EmaLookup<'_>,
    cell_lines: CellLines<'_>,
    transfer: &TransferPolicy,
    exposure: &exposure::ExposureRoute<'_>,
    on_stage: &mut (dyn FnMut(RunStage) + Send),
) -> Result<(Layer1Report, Layer2Report, Layer3Report), Layer3Error> {
    on_stage(RunStage::SelectingTargetsAndCompounds);
    let (l1, l2) = dr_layer2::run_live_case(
        fetcher, l2_inputs, case, config, l1_inputs, route, cell_lines,
    )
    .await?;
    on_stage(RunStage::Verifying);
    let l3 = verify_live(fetcher, case, &l1, &l2, ema, transfer, exposure).await?;
    Ok((l1, l2, l3))
}

/// The Layer 3 half of [`run_live_case`]: run the live direction check and
/// identity resolution for every `(compound, target)` pair the Layer 1 and
/// Layer 2 reports name, then [`verify_case`] over the results.
///
/// `case` is the case the Layer 1 report was run for; the hazard keywords
/// passed to each direction check are derived from it.
pub async fn verify_live(
    fetcher: &Fetcher,
    case: &CaseInput,
    l1: &Layer1Report,
    l2: &Layer2Report,
    ema: &EmaLookup<'_>,
    transfer: &TransferPolicy,
    exposure: &exposure::ExposureRoute<'_>,
) -> Result<Layer3Report, Layer3Error> {
    let hazard_keywords = derive_phenotype_hazard_keywords(case);
    let onsides = OnSidesLibrary::builtin();

    // Map target symbol -> Layer 1c CeilingAssessment
    let mut ceiling_by_target: BTreeMap<String, CeilingAssessment> = BTreeMap::new();
    if let Layer1Verdict::Targets { candidates, .. } = &l1.verdict {
        for c in candidates {
            ceiling_by_target.insert(c.target.symbol().to_string(), c.ceiling.clone());
        }
    }

    // Collect `(compound, target_symbol)` pairs that need live OpenFDA + PubTator direction checks.
    let mut pairs_to_check: Vec<(String, String)> = Vec::new();
    for tr in &l2.target_reports {
        let t_sym = tr.target.symbol().to_string();
        for sh in tr
            .signature_report
            .hits
            .iter()
            .chain(&tr.signature_report.opposing_measurements)
        {
            pairs_to_check.push((sh.compound.clone(), t_sym.clone()));
        }
        for lh in &tr.literature_hits {
            pairs_to_check.push((lh.compound.clone(), t_sym.clone()));
        }
    }
    if let Some(pr) = &l2.pathway_report {
        // Every comparator, not two names (`D-077`). The audit below cannot
        // read a label this loop did not fetch, and an unchecked compound
        // resolves to `Unresolved` -- which invariant 7 refuses for the right
        // reason under a claim nobody established.
        for d in &pr.drug_candidates {
            pairs_to_check.push((d.compound.clone(), d.pathway_node_symbol.clone()));
        }
    }
    if let Some(kg) = &l2.kg_prior_report {
        for row in kg.top_indications.iter().take(KG_PREDICTIONS_AUDITED) {
            pairs_to_check.push((row.drug.clone(), l1.disease_gene.symbol().to_string()));
        }
    }

    let mut safety_map: BTreeMap<(String, String), SafetyVerdict> = BTreeMap::new();
    // `D-036`: identity is resolved from the same OpenFDA label the direction
    // check already fetches, so the approval gate costs no extra request.
    let mut compound_map: BTreeMap<String, CompoundRef> = BTreeMap::new();
    for (compound, target_sym) in pairs_to_check {
        let key = (compound.to_ascii_uppercase(), target_sym.clone());
        if safety_map.contains_key(&key) {
            continue;
        }
        let ceiling = ceiling_by_target.get(&target_sym);
        let (verdict, compound_ref) = run_direction_check(
            fetcher,
            &compound,
            &target_sym,
            ceiling,
            &hazard_keywords,
            &onsides,
            ema,
        )
        .await?;
        compound_map.insert(compound.to_ascii_uppercase(), compound_ref);
        safety_map.insert(key, verdict);
    }

    let peaks = exposure::gather(fetcher, exposure, l2, &compound_map)
        .await
        .map_err(DirectionError::from)?;
    Ok(verify_case(
        l1,
        l2,
        &safety_map,
        &compound_map,
        transfer,
        &peaks,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use dr_core::candidate::{RiskTier, SafetyFlag};
    use dr_core::candidate::{Slot, SlotFailure, SlotState};
    use dr_core::evidence::{
        ClaimType, Confidence, Evidence, ExperimentalCondition, Levels, Measurand, MeasuredEffect,
    };
    use dr_core::gene::known;
    use dr_core::ids::{EvidenceId, Pmid};
    use dr_core::provenance::{L1000Tier, Provenance};
    use dr_layer1::{
        CompositeScore, MolecularConsequence, TargetCandidate, TargetRole, VariantAssessment,
        Zygosity,
    };
    use dr_layer2::TargetCompoundReport;
    use dr_layer2::kg_prior::{KgPriorReport, KgPriorRow};
    use dr_layer2::literature::LiteratureCompoundHit;
    use dr_layer2::pathway::{PathwayDrugCandidate, PathwayReport};
    use dr_layer2::signature::{
        EffectEvidence, SignatureCompoundHit, SignatureSourceKind, TargetSignatureReport,
    };
    use dr_sources::pubtator::RelationType;

    /// Compound identities as the live pipeline resolves them, taken from the
    /// real cached OpenFDA SPL labels so the fixture cannot be kinder than
    /// production (`D-036`). The four with no cached label resolve to
    /// `Unresolved`, which is what they are: `PINITOL` is a dietary
    /// supplement, `OXYPURINOL` is allopurinol's active metabolite and was
    /// never marketed, and `2 4 THIAZOLIDINEDIONE` is a bare chemical name.
    #[test]
    fn rows_of_one_source_are_one_support_and_each_support_names_its_source() {
        let hit = |fold: f64, source: &str| {
            let eff = MeasuredEffect::new(
                "Example compound",
                known::cdkl2().unwrap(),
                fold.log2(),
                Measurand::Transcript,
                "example cells",
                ExperimentalCondition::Unstated,
                Levels::NotAvailable,
                Provenance::database(
                    dr_core::provenance::DbSource::Other(source.into()),
                    "row",
                    Utc.with_ymd_and_hms(2026, 11, 25, 0, 0, 0).unwrap(),
                ),
            )
            .unwrap();
            SignatureCompoundHit {
                compound: "Example compound".into(),
                source_kind: SignatureSourceKind::DirectCellScreen,
                cell_line_or_model: "example cells".into(),
                dose: None,
                timepoint: None,
                tissue_matched: true,
                effect: EffectEvidence::Quantified(Box::new(eff)),
                tissue_replication: TissueReplication::NotApplicable,
                transfer: dr_layer2::transfer::TransferEvidence::NotApplicable,
            }
        };
        let trial = "a table [supplied by the user; on trial]";
        let hits = [
            hit(2.0, trial),
            hit(3.0, trial),
            hit(4.0, trial),
            hit(2.0, "another file"),
            hit(0.5, "a third file"),
        ];
        let support = supporting_measurements(&hits, "example COMPOUND", Direction::Up);
        let labels: Vec<&str> = support.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "2.00x in example cells, from a table [supplied by the user; on trial]",
                "2.00x in example cells, from another file",
            ],
            "three rows of one file count once, and a row the other way not at all"
        );
    }

    fn compound_identities() -> BTreeMap<String, CompoundRef> {
        use dr_core::compound::{ApprovalPathway, CompoundAccession, RegulatoryStatus};
        let approved = |name: &str, app: &str, unii: &str| {
            let pathway = ApprovalPathway::from_application_number(app)
                .expect("fixture application numbers are real approvals");
            CompoundRef::new(
                name,
                RegulatoryStatus::Approved {
                    pathway,
                    application_number: app.into(),
                    accession: CompoundAccession::unii(unii).unwrap(),
                },
            )
            // As the direction check records it: the matched label's name.
            .resolved_as(name.to_ascii_uppercase())
        };
        let mut m = BTreeMap::new();
        for c in [
            approved("Allopurinol", "ANDA075798", "63CZ7GJN5I"),
            approved("Clozapine", "ANDA201824", "J60AR2IKIC"),
            approved("Cytarabine", "ANDA206190", "04079A1RDZ"),
            approved("Metformin", "NDA208026", "786Z46389E"),
        ] {
            m.insert(c.name().to_ascii_uppercase(), c);
        }
        for unresolved in ["PINITOL", "OXYPURINOL", "2 4 THIAZOLIDINEDIONE"] {
            m.insert(unresolved.to_string(), CompoundRef::unresolved(unresolved));
        }
        m
    }

    #[test]
    fn a_withheld_record_written_before_d076_loads_and_says_safety_is_unrecorded() {
        // `crates/store/tests/fixtures/adss1.json` holds 15 such records --
        // the evidence store embeds whole reports -- and none of them carries
        // a `safety` key. It must load as "not recorded" rather than as a
        // verdict with no flags, which would read as a label the pass found
        // nothing on (`D-023`).
        // The shapes are copied from that fixture rather than invented, so
        // this test fails if the record format moves under it.
        let old = r#"{
            "compound": "sirolimus",
            "compound_ref": {"name": "sirolimus", "resolved_as": "SIROLIMUS",
                "status": {"status": "approved", "pathway": "abbreviated_new_drug",
                           "application_number": "ANDA201676",
                           "accession": {"unii": "W36ZG6FT64"}}},
            "target": {"accession": {"namespace": "ncbi_gene", "id": 159},
                       "symbol": "ADSS2", "prior_symbols": []},
            "source_engine": "Engine S (L1000)",
            "build_error": "missing slots",
            "slots": {"target_justification": {"state": "filled"},
                      "compound_to_target": {"state": "unfilled"},
                      "tissue_context": {"state": "unfilled"},
                      "safety_direction": {"state": "filled_but_failed",
                                           "failure": "direction_check_not_passed"}},
            "isoform_resolution": {"status": "resolved",
                "accession": {"namespace": "ncbi_gene", "id": 159}, "symbol": "ADSS2",
                "method": "l1000_probe_gene_id", "note": "probe resolved"},
            "rationale": "no measured effect",
            "counter_evidence": {"items": [], "literature": {"state": "not_searched"}}
        }"#;
        let wc: WithheldCandidate = serde_json::from_str(old).unwrap();
        assert_eq!(wc.safety, WithheldSafety::NotRecorded);
        // That record's Slot 4 ran and failed, so "nothing is carried" here
        // means the report does not say what the pass found -- not that no
        // pass happened, which is the other thing `NotRecorded` can mean and
        // which the slot report is what distinguishes (`D-076`).
        assert!(!wc.slots.safety_direction.is_unfilled());
        assert_eq!(
            wc.safety_summary(),
            "not carried by this report, which predates `D-076`"
        );

        // The wire shape is internally tagged like the rest of these reports,
        // and an internally tagged enum is the one serde form with runtime
        // failure modes, so it is round-tripped rather than assumed.
        let evaluated = WithheldSafety::Evaluated {
            risk: RiskTier::Low,
            flags: vec![SafetyFlag::discounted("indication accounts for it")],
        };
        let json = serde_json::to_string(&evaluated).unwrap();
        assert!(json.contains(r#""state":"evaluated""#), "{json}");
        assert_eq!(
            serde_json::from_str::<WithheldSafety>(&json).unwrap(),
            evaluated
        );
        assert_eq!(
            serde_json::to_string(&WithheldSafety::NotRecorded).unwrap(),
            r#"{"state":"not_recorded"}"#
        );
    }

    #[test]
    fn verify_case_emits_four_slot_allopurinol_with_drugmech_path_and_withholds_clozapine_oxypurinol_and_cancer_line_l1000()
     {
        let cdkl5 = known::cdkl5().unwrap();
        let cdkl2 = known::cdkl2().unwrap();
        let p_silvestre = Provenance::primary(Pmid::new(38326557).unwrap(), None);

        let case = CaseInput {
            case_id: "cdkl5_n1".into(),
            disease_name: "CDKL5 deficiency disorder".into(),
            disease_id: Some("MONDO:0010396".into()),
            gene_symbol: "CDKL5".into(),
            variant_hgvs: None,
            consequence: MolecularConsequence::DeletionNoTranscript,
            zygosity: Zygosity::Heterozygous,
            sex: None,
            target_tissues: vec!["Brain_Cortex".into()],
            phenotypes_hpo: vec!["HP:0001250".into()],
            current_medications_rxnorm: vec![],
            age_at_onset: None,
            prior_treatments: vec![],
        };

        let slot1_ev = Evidence {
            id: EvidenceId::new("slot1-cdkl2").unwrap(),
            claim: ClaimType::FunctionallyRedundantWith,
            subject: "CDKL2".into(),
            object: "CDKL5".into(),
            provenance: p_silvestre.clone(),
            confidence: Confidence::new(0.85).unwrap(),
            statement: "CDKL2 compensates for CDKL5 loss in mouse brain (Silvestre 2024)".into(),
        };

        let l1 = Layer1Report {
            case: case.clone(),
            disease_gene: cdkl5.clone(),
            variant_assessment: VariantAssessment::evaluate(&case, true),
            verdict: Layer1Verdict::Targets {
                candidates: vec![TargetCandidate {
                    target: cdkl2.clone(),
                    role: TargetRole::CompensatingParalog,
                    direction: Direction::Up,
                    composite_score: 0.615,
                    composite: CompositeScore::measured(0.615, 0.80).unwrap(),
                    scored_dimensions: 5,
                    rationale: "top paralog".into(),
                    slot1_evidence: slot1_ev.clone(),
                    ceiling: CeilingAssessment {
                        risk_tier: dr_core::RiskTier::Moderate,
                        flags: vec![],
                    },
                    dimensions: None,
                    abundance: dr_layer1::ParalogAbundance::NotMeasured {
                        reason: "test fixture: abundance not measured".into(),
                    },
                    class: dr_core::GeneClass::KinaseOrPhosphatase,
                    class_source: Some("Kinase".into()),
                }],
                dropped: vec![],
            },
            weights: dr_rank::WeightVector::designed(),
        };

        let allo_eff = MeasuredEffect::new(
            "Allopurinol",
            cdkl2.clone(),
            2.53_f64.log2(),
            Measurand::Transcript,
            "Human iPSC-derived NGN2 glutamatergic neurons (Rarebase Function screen)",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            p_silvestre.clone(),
        )
        .unwrap()
        .with_padj(0.059);

        let pinitol_eff = MeasuredEffect::new(
            "pinitol",
            cdkl2.clone(),
            1.61,
            Measurand::Transcript,
            "SigCom LINCS L1000 PC3",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            p_silvestre.clone(),
        )
        .unwrap()
        .with_l1000_tier(L1000Tier::Bing)
        .unwrap();

        let l2 = Layer2Report {
            case_id: "cdkl5_n1".into(),
            disease_name: "CDKL5 deficiency disorder".into(),
            disease_gene: cdkl5.clone(),
            target_reports: vec![TargetCompoundReport {
                extraction: dr_layer2::literature::ExtractionFunnel::not_run(),
                target: cdkl2.clone(),
                target_class: dr_core::GeneClass::KinaseOrPhosphatase,
                class_source: Some("Kinase".into()),
                direction: Direction::Up,
                slot1_justification: Some(slot1_ev),
                literature_hits: vec![LiteratureCompoundHit {
                    compound: "Cytarabine".into(),
                    chemical_entity_id: "@CHEMICAL_Cytarabine".into(),
                    target: cdkl2.clone(),
                    direction: Direction::Up,
                    relation_type: RelationType::PositiveCorrelate,
                    matched_gene_symbol: "CDKL2".into(),
                    isoform_resolved: true,
                    isoform_note: "inline NCBIGene:8999".into(),
                    papers: vec![],
                    measured_effect: None,
                }],
                signature_report: TargetSignatureReport {
                    target: cdkl2.clone(),
                    direction: Direction::Up,
                    l1000_tier: L1000Tier::Bing,
                    l1000_matched_symbol: Some("CDKL2".into()),
                    l1000_queried: true,
                    hits: vec![
                        SignatureCompoundHit {
                            compound: "Allopurinol".into(),
                            source_kind: SignatureSourceKind::DirectCellScreen,
                            cell_line_or_model: "NGN2 neurons".into(),
                            dose: Some("10 uM".into()),
                            timepoint: Some("24 h".into()),
                            tissue_matched: true,
                            // Rarebase NGN2 screen: a real measured fold change,
                            // which is why this anchor can fill Slot 2 at all.
                            effect: EffectEvidence::Quantified(Box::new(allo_eff.clone())),
                            tissue_replication: TissueReplication::NotApplicable,
                            transfer: dr_layer2::transfer::TransferEvidence::NotApplicable,
                        },
                        SignatureCompoundHit {
                            compound: "pinitol".into(),
                            source_kind: SignatureSourceKind::SigComLincsL1000,
                            cell_line_or_model: "PC3".into(),
                            dose: Some("0.125 uM".into()),
                            timepoint: Some("24 h".into()),
                            tissue_matched: false,
                            // `D-033`: a SigCom LINCS hit has a direction and no
                            // magnitude. The fixture says so, because that is
                            // what the live path now produces — the previous
                            // `MeasuredEffect` here was a rank statistic wearing
                            // a fold change's name.
                            effect: EffectEvidence::DirectionOnly {
                                direction: Direction::Up,
                                statistic: "SigCom LINCS L1000 PC3 single-gene rank enrichment \
                                            z=1.7319 (not a fold change), L1000 tier Bing, \
                                            dose=0.125 uM, time=24 h"
                                    .into(),
                                provenance: pinitol_eff.provenance().clone(),
                            },
                            tissue_replication: TissueReplication::NotApplicable,
                            transfer: dr_layer2::transfer::TransferEvidence::NotApplicable,
                        },
                    ],
                    opposing_measurements: vec![
                        SignatureCompoundHit {
                            compound: "Lowerol".into(),
                            source_kind: SignatureSourceKind::DirectCellScreen,
                            cell_line_or_model: "NGN2 neurons".into(),
                            dose: Some("10 uM".into()),
                            timepoint: Some("24 h".into()),
                            tissue_matched: true,
                            effect: EffectEvidence::Quantified(Box::new(
                                MeasuredEffect::new(
                                    "Lowerol",
                                    cdkl2.clone(),
                                    -1.0,
                                    Measurand::Transcript,
                                    "Human iPSC-derived NGN2 glutamatergic neurons",
                                    ExperimentalCondition::Unstated,
                                    Levels::NotAvailable,
                                    p_silvestre.clone(),
                                )
                                .unwrap(),
                            )),
                            tissue_replication: TissueReplication::NotApplicable,
                            transfer: dr_layer2::transfer::TransferEvidence::NotApplicable,
                        },
                        SignatureCompoundHit {
                            compound: "Allopurinol".into(),
                            source_kind: SignatureSourceKind::DirectCellScreen,
                            cell_line_or_model: "NGN2 neurons".into(),
                            dose: Some("10 uM".into()),
                            timepoint: Some("24 h".into()),
                            tissue_matched: true,
                            effect: EffectEvidence::Quantified(Box::new(
                                MeasuredEffect::new(
                                    "Allopurinol",
                                    cdkl2.clone(),
                                    -0.5,
                                    Measurand::Transcript,
                                    "Human iPSC-derived NGN2 glutamatergic neurons",
                                    ExperimentalCondition::Unstated,
                                    Levels::NotAvailable,
                                    p_silvestre.clone(),
                                )
                                .unwrap(),
                            )),
                            tissue_replication: TissueReplication::NotApplicable,
                            transfer: dr_layer2::transfer::TransferEvidence::NotApplicable,
                        },
                    ],
                    proposed_screen: None,
                },
                slot2_effects: vec![allo_eff, pinitol_eff],
                // `D-062`, end to end: PubTator indexes Cytarabine moving
                // CDKL2 against the route in 4 publications and with it in 1.
                counter_literature: {
                    let rel = |kind, n| dr_layer2::literature::SourcedRelation {
                        relation: dr_sources::pubtator::Relation {
                            relation: kind,
                            source: "@CHEMICAL_Cytarabine".into(),
                            target: "@GENE_CDKL2".into(),
                            publications: n,
                        },
                        provenance: p_silvestre.clone(),
                    };
                    CounterLiterature::Searched {
                        supporting: vec![rel(RelationType::PositiveCorrelate, 1)],
                        opposing: vec![rel(RelationType::NegativeCorrelate, 4)],
                    }
                },
            }],
            pathway_report: Some(PathwayReport {
                seed_symbol: "CDKL5".into(),
                seed_ensembl_id: "ENSG00000008086".into(),
                pathways: vec![],
                inspected_nodes: vec![],
                drug_candidates: vec![PathwayDrugCandidate {
                    compound: "OXYPURINOL".into(),
                    chembl_id: "CHEMBL859".into(),
                    max_clinical_stage: "PHASE_2_3".into(),
                    action_type: "INHIBITOR".into(),
                    mechanism_of_action: "Xanthine dehydrogenase inhibitor".into(),
                    pathway_node_symbol: "XDH".into(),
                    pathway_node_ensembl: "ENSG00000158125".into(),
                    node_relationship: "purine salvage partner".into(),
                    provenance: p_silvestre,
                }],
            }),
            kg_prior_report: Some(KgPriorReport {
                total_drugs_scored: 7957,
                promiscuous_hubs_flagged: 4,
                collapsed_embeddings_flagged: 2496,
                top_indications: vec![KgPriorRow {
                    rank: 1,
                    drug_id: "DB00363".into(),
                    drug: "Clozapine".into(),
                    score: 3.548,
                    percentile: 100.0,
                    promiscuous_hub: false,
                    collapsed_embedding: false,
                    adjusted_score: 3.548,
                }],
                top_contraindications: vec![],
                audited_compounds: vec![],
            }),
        };

        let onsides = OnSidesLibrary::builtin();
        let when = Utc.with_ymd_and_hms(2026, 10, 18, 0, 0, 0).unwrap();
        let kws = derive_phenotype_hazard_keywords(&case);

        // Every compound here is a real marketed drug, so every one gets a
        // label. Slot 4 fails closed when no label was retrieved (`D-034`), so
        // passing `None` would make all five fail for a reason that has nothing
        // to do with what this test is about — and would have let the
        // withholding reasons below pass for the wrong cause.
        let mut safety_map = BTreeMap::new();
        for (comp, sym, boxed) in [
            ("ALLOPURINOL", "CDKL2", None),
            ("PINITOL", "CDKL2", None),
            ("CYTARABINE", "CDKL2", None),
            ("OXYPURINOL", "XDH", None),
            // Clozapine's seizure boxed warning is the thing that must fail its
            // direction check, per the withheld-candidate assertions below.
            (
                "CLOZAPINE",
                "CDKL5",
                Some("WARNING: SEIZURE AND MYOCARDITIS"),
            ),
        ] {
            let lbl = dr_sources::openfda::OpenFdaLabel {
                id: format!("lbl-{}", comp.to_ascii_lowercase()),
                boxed_warning: boxed.map(|b| vec![b.to_string()]).unwrap_or_default(),
                ..Default::default()
            };
            let prov = Provenance::database(
                dr_core::provenance::DbSource::OpenFda,
                format!("lbl-{}", comp.to_ascii_lowercase()),
                when,
            );
            safety_map.insert(
                (comp.into(), sym.into()),
                direction::evaluate_safety_direction(
                    comp,
                    sym,
                    None,
                    &kws,
                    Some(&(lbl, prov)),
                    &[],
                    &onsides,
                    when,
                ),
            );
        }

        let l3 = verify_case(
            &l1,
            &l2,
            &safety_map,
            &compound_identities(),
            &TransferPolicy::NotSet,
            &exposure::LabelPeaks::NotAsked,
        );

        // Exactly 1 candidate passes all 4 slots: Allopurinol -> CDKL2
        assert_eq!(l3.emitted_candidates.len(), 1);
        let vc = &l3.emitted_candidates[0];
        assert_eq!(vc.candidate.compound().name(), "Allopurinol");
        assert_eq!(
            vc.candidate.compound().accession().map(|a| a.to_string()),
            Some("UNII:63CZ7GJN5I".to_string()),
            "an emitted candidate carries a resolved accession (`D-036`)"
        );
        assert_eq!(vc.candidate.target().symbol(), "CDKL2");
        assert_eq!(vc.mechanism_path.nodes.len(), 5);
        assert_eq!(vc.mechanism_path.edges.len(), 4);
        assert!(vc.mechanism_path.summary_chain.contains("Allopurinol"));

        // Withheld candidates include:
        // - pinitol (missing Slot 3 TissueContext due to PC3 cancer line)
        // - Cytarabine (missing Slot 2 & Slot 3)
        // - OXYPURINOL (missing Slot 2 + Sekine 2023 counter-evidence)
        // - Clozapine (missing Slot 2 + DirectionCheckFailed on seizure boxed warning)
        assert_eq!(l3.withheld_candidates.len(), 4);
        let cyt = l3
            .withheld_candidates
            .iter()
            .find(|w| w.compound == "Cytarabine")
            .unwrap();
        assert_eq!(
            cyt.slots.compound_to_target,
            SlotState::FilledButFailed {
                failure: SlotFailure::ContradictedByLiterature
            },
            "the contradiction reaches the slot report (D-062)"
        );
        assert!(
            cyt.build_error.starts_with("Slot 2 is contradicted")
                && cyt.build_error.contains("also unfilled"),
            "{}",
            cyt.build_error
        );
        let cloz = l3
            .withheld_candidates
            .iter()
            .find(|w| w.compound == "Clozapine")
            .unwrap();
        assert_eq!(
            cloz.slots.safety_direction,
            SlotState::FilledButFailed {
                failure: SlotFailure::DirectionCheckNotPassed
            },
            "a failed direction check is a slot-4 event, not an absence (D-037)"
        );
        assert!(cloz.slots.state(Slot::CompoundToTarget).is_unfilled());
        // And the verdict Slot 4's state came from travels with the record
        // (`D-076`), so a reader can see which flag failed it rather than
        // taking the state's word for it (`D-042`).
        let WithheldSafety::Evaluated { risk, flags } = &cloz.safety else {
            panic!("clozapine's pass ran, so its reading is carried: {cloz:?}");
        };
        assert_eq!(*risk, RiskTier::High);
        assert!(flags.iter().any(|f| f.blocks()), "{flags:?}");
        // What the field adds over `slots` is the flags, never the fact that a
        // pass happened: this run carries a reading for every candidate whose
        // Slot 4 was reached, and for none of the others.
        for w in &l3.withheld_candidates {
            assert_eq!(
                w.safety == WithheldSafety::NotRecorded,
                w.slots.safety_direction.is_unfilled(),
                "{}: {:?} against slot4 {}",
                w.compound,
                w.safety,
                w.slots.safety_direction
            );
        }

        let oxy = l3
            .withheld_candidates
            .iter()
            .find(|w| w.compound == "OXYPURINOL")
            .unwrap();
        assert!(oxy.counter_evidence.has_mechanistic_weakness());

        // `D-086`: every record above is in exactly one outcome list.
        let records = l3.outcomes.records().expect("a run sorts its records");
        // Each four-slot record has exactly one sorted record pointing at
        // it, and that record names the same compound and target.
        let mut emitted_seen = vec![0; l3.emitted_candidates.len()];
        let mut withheld_seen = vec![0; l3.withheld_candidates.len()];
        for r in records {
            match r.detail {
                RecordDetail::Emitted { index } => {
                    let v = &l3.emitted_candidates[index];
                    assert_eq!(v.candidate.compound(), &r.compound);
                    assert_eq!(v.candidate.target(), &r.target);
                    emitted_seen[index] += 1;
                }
                RecordDetail::Withheld { index } => {
                    let w = &l3.withheld_candidates[index];
                    assert_eq!(w.compound_ref, r.compound);
                    assert_eq!(w.target, r.target);
                    assert_eq!(w.source_engine, r.source_engine);
                    withheld_seen[index] += 1;
                }
                RecordDetail::NotCarried => {}
            }
        }
        assert!(emitted_seen.iter().chain(&withheld_seen).all(|n| *n == 1));

        // A screen row that lowered the target is rejected, with its amount,
        // and is in neither four-slot list.
        let rejected = l3.outcomes.in_list(dr_core::outcome::OutcomeList::Rejected);
        let lowerol = rejected
            .iter()
            .find(|r| r.compound.name() == "Lowerol")
            .expect("the opposing row is sorted");
        assert_eq!(lowerol.detail, RecordDetail::NotCarried);
        assert!((lowerol.outcome.amounts.as_ref().unwrap().fold_change - 0.5).abs() < 1e-9);
        assert!(!lowerol.outcome.labels.approved_drug);
        assert!(
            l3.withheld_candidates
                .iter()
                .all(|w| w.compound != "Lowerol")
        );
        // A knowledge-graph record says what it is, not that the disease
        // gene is unjustified.
        for r in records
            .iter()
            .filter(|r| r.source_engine.starts_with("Engine K"))
        {
            assert!(r.outcome.reason.contains("knowledge-graph prediction"));
        }
        // The anchor's effect is a screening concentration, so it is
        // unresolved on exposure however complete its four slots are.
        let allo = records
            .iter()
            .find(|r| r.compound.name() == "Allopurinol" && r.target.symbol() == "CDKL2")
            .unwrap();
        assert_eq!(allo.outcome.list, OutcomeList::Unresolved);
        assert_eq!(allo.outcome.gap, Some(GapType::Exposure));
        assert_eq!(allo.outcome.labels.dose_basis, DoseBasis::Screening);
        // Another row of the same screen lowered CDKL2 with this compound,
        // and the supporting record says so.
        assert_eq!(allo.outcome.labels.opposing_measurements, 1);
        assert_eq!(allo.outcome.labels.cautions().len(), 1);
        assert!(allo.outcome.labels.cautions()[0].contains("OPPOSITE WAY"));
        assert_eq!(
            l3.outcomes
                .in_list(dr_core::outcome::OutcomeList::Rejected)
                .iter()
                .filter(|r| r
                    .outcome
                    .reason
                    .contains("direct measurement in the disease's tissue"))
                .count(),
            2
        );

        // `D-087`: with a label peak at or above the 10 uM tested, the same
        // record's dose basis is a label dose in blood. Its levels are
        // not known in this fixture, so it is unresolved on that instead.
        let peaks = exposure::LabelPeaks::Asked(BTreeMap::from([(
            "ALLOPURINOL".to_string(),
            exposure::LabelPeak {
                peak: Ok(dr_core::exposure::PlasmaPeak {
                    level: dr_core::exposure::Concentration::parse("3 mcg/mL").unwrap(),
                    dose: "300 mg".into(),
                    quote: "maximum plasma levels of about 3 mcg/mL".into(),
                    label: "ALLOPURINOL".into(),
                    read_by: "test".into(),
                }),
                molecular_weight: Some((136.11, "test".into())),
            },
        )]));
        let with_peaks = verify_case(
            &l1,
            &l2,
            &safety_map,
            &compound_identities(),
            &TransferPolicy::NotSet,
            &peaks,
        );
        let allo = with_peaks
            .outcomes
            .records()
            .unwrap()
            .iter()
            .find(|r| r.compound.name() == "Allopurinol" && r.target.symbol() == "CDKL2")
            .unwrap();
        assert_eq!(allo.outcome.labels.dose_basis, DoseBasis::ApprovedHuman);
        assert_eq!(allo.outcome.gap, Some(GapType::NoData));
        assert!(
            allo.outcome
                .labels
                .cautions()
                .iter()
                .any(|c| c.contains("BLOOD LEVEL ONLY"))
        );
        // Looking up blood levels changes no four-slot list.
        assert_eq!(with_peaks.emitted_candidates, l3.emitted_candidates);
        assert_eq!(with_peaks.withheld_candidates, l3.withheld_candidates);
        // Clozapine keeps its place in a list and carries its safety flag.
        let cloz_sorted = records
            .iter()
            .find(|r| r.compound.name().eq_ignore_ascii_case("clozapine"))
            .unwrap();
        assert_eq!(cloz_sorted.outcome.list, OutcomeList::Unresolved);
        assert!(
            cloz_sorted
                .outcome
                .labels
                .cautions()
                .iter()
                .any(|c| c.starts_with("SAFETY FLAG")),
            "{:?}",
            cloz_sorted.outcome.labels
        );

        // Also test Engine L emission (Metformin -> ADSS2) and unresolved isoform withholding
        let adss1 = known::adss1().unwrap();
        let adss2 = known::adss2().unwrap();
        let p_cheng = Provenance::primary(Pmid::new(36058289).unwrap(), None);
        let met_eff = MeasuredEffect::new(
            "Metformin",
            adss2.clone(),
            0.85,
            Measurand::TranscriptAndProtein,
            "Rat skeletal muscle in vivo (qPCR + Western blot)",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            p_cheng.clone(),
        )
        .unwrap();

        let adss_case = CaseInput {
            case_id: "adss1".into(),
            disease_name: "ADSS1 myopathy".into(),
            disease_id: None,
            gene_symbol: "ADSS1".into(),
            target_tissues: vec!["Muscle_Skeletal".into()],
            ..case
        };
        let s1_adss = Evidence {
            id: EvidenceId::new("slot1-adss2").unwrap(),
            claim: ClaimType::ParalogOf,
            subject: "ADSS2".into(),
            object: "ADSS1".into(),
            provenance: p_cheng.clone(),
            confidence: Confidence::new(0.84).unwrap(),
            statement: "ADSS2 paralog".into(),
        };
        let l1_adss = Layer1Report {
            case: adss_case.clone(),
            disease_gene: adss1.clone(),
            variant_assessment: VariantAssessment::evaluate(&adss_case, false),
            verdict: Layer1Verdict::Targets {
                candidates: vec![TargetCandidate {
                    target: adss2.clone(),
                    role: TargetRole::CompensatingParalog,
                    direction: Direction::Up,
                    composite_score: 0.84,
                    composite: CompositeScore::measured(0.84, 0.70).unwrap(),
                    scored_dimensions: 4,
                    rationale: "paralog".into(),
                    slot1_evidence: s1_adss.clone(),
                    ceiling: CeilingAssessment {
                        risk_tier: dr_core::RiskTier::Low,
                        flags: vec![],
                    },
                    dimensions: None,
                    abundance: dr_layer1::ParalogAbundance::NotMeasured {
                        reason: "test fixture: abundance not measured".into(),
                    },
                    class: dr_core::GeneClass::KinaseOrPhosphatase,
                    class_source: Some("Kinase".into()),
                }],
                dropped: vec![],
            },
            weights: dr_rank::WeightVector::designed(),
        };
        let l2_adss = Layer2Report {
            case_id: "adss1".into(),
            disease_name: "ADSS1 myopathy".into(),
            disease_gene: adss1.clone(),
            target_reports: vec![TargetCompoundReport {
                extraction: dr_layer2::literature::ExtractionFunnel::not_run(),
                target: adss2.clone(),
                target_class: dr_core::GeneClass::MetabolicEnzyme,
                class_source: Some("Ligase".into()),
                direction: Direction::Up,
                slot1_justification: Some(s1_adss),
                literature_hits: vec![
                    LiteratureCompoundHit {
                        compound: "Metformin".into(),
                        chemical_entity_id: "@CHEMICAL_Metformin".into(),
                        target: adss2.clone(),
                        direction: Direction::Up,
                        relation_type: RelationType::PositiveCorrelate,
                        matched_gene_symbol: "ADSS".into(),
                        isoform_resolved: true,
                        isoform_note: "ABclonal A6516 -> P30520".into(),
                        papers: vec![],
                        measured_effect: Some(met_eff.clone()),
                    },
                    LiteratureCompoundHit {
                        compound: "2 4 thiazolidinedione".into(),
                        chemical_entity_id: "@CHEMICAL_TZD".into(),
                        target: adss2.clone(),
                        direction: Direction::Up,
                        relation_type: RelationType::PositiveCorrelate,
                        matched_gene_symbol: "ADSS".into(),
                        isoform_resolved: false,
                        isoform_note: "unresolved alias".into(),
                        papers: vec![],
                        measured_effect: None,
                    },
                ],
                signature_report: TargetSignatureReport {
                    target: adss2.clone(),
                    direction: Direction::Up,
                    l1000_tier: L1000Tier::Bing,
                    l1000_matched_symbol: Some("ADSS".into()),
                    l1000_queried: false,
                    hits: vec![],
                    opposing_measurements: Vec::new(),
                    proposed_screen: Some(ProposedScreen::new(
                        adss2.clone(),
                        Direction::Up,
                        dr_core::GeneClass::MetabolicEnzyme,
                        &["Muscle_Skeletal".into()],
                        "confirm".into(),
                    )),
                },
                slot2_effects: vec![met_eff],
                counter_literature: CounterLiterature::NotSearched,
            }],
            pathway_report: None,
            kg_prior_report: None,
        };
        let mut sm_adss = BTreeMap::new();
        // The real hazard list, not `&[]`. An empty one now blocks Slot 4 — a
        // direction check with nothing to search for has tested nothing, so it
        // cannot clear a compound. Passing `&[]` here would be asserting the
        // bug this crate's `an_underivable_hazard_list_blocks_the_slot_instead_of_clearing_it`
        // was written to catch.
        let adss_kws = direction::derive_phenotype_hazard_keywords(&l1_adss.case);
        assert!(adss_kws.iter().any(|k| k == "myopathy"));
        // Metformin is a marketed drug and gets its real boxed warning, which
        // is lactic acidosis — not a myopathy hazard, so it clears Slot 4 on a
        // label that was read. `2 4 THIAZOLIDINEDIONE` is a bare chemical with
        // no SPL label, and gets none: under `D-034` it now fails Slot 4 closed,
        // which is the correct answer for something that is not a drug. It was
        // already the withheld candidate here, so the count is unchanged.
        for (comp, lbl) in [
            (
                "METFORMIN",
                Some(dr_sources::openfda::OpenFdaLabel {
                    id: "lbl-metformin".into(),
                    boxed_warning: vec!["WARNING: LACTIC ACIDOSIS".into()],
                    ..Default::default()
                }),
            ),
            ("2 4 THIAZOLIDINEDIONE", None),
        ] {
            let labelled = lbl.map(|l| {
                (
                    l,
                    Provenance::database(
                        dr_core::provenance::DbSource::OpenFda,
                        "lbl-metformin",
                        when,
                    ),
                )
            });
            sm_adss.insert(
                (comp.into(), "ADSS2".into()),
                direction::evaluate_safety_direction(
                    comp,
                    "ADSS2",
                    None,
                    &adss_kws,
                    labelled.as_ref(),
                    &[],
                    &onsides,
                    when,
                ),
            );
        }
        let l3_adss = verify_case(
            &l1_adss,
            &l2_adss,
            &sm_adss,
            &compound_identities(),
            &TransferPolicy::NotSet,
            &exposure::LabelPeaks::NotAsked,
        );
        assert_eq!(l3_adss.emitted_candidates.len(), 1);
        assert_eq!(
            l3_adss.emitted_candidates[0].candidate.compound().name(),
            "Metformin"
        );
        assert_eq!(l3_adss.withheld_candidates.len(), 1);
        assert_eq!(l3_adss.proposed_screens.len(), 1);

        // `D-074`: the screen is assembled from what this run considered for
        // the target, and the only candidate here is `2 4 THIAZOLIDINEDIONE`,
        // which is not a drug — counted, not listed (invariant 7). The
        // shortlist it replaces was the first five Engine S hits in vector
        // order and would have printed that string as a drug to screen.
        let ps = &l3_adss.proposed_screens[0];
        match &ps.shortlist {
            dr_core::screen::Shortlist::Assembled(a) => {
                assert_eq!((a.considered, a.not_approved, a.entries.len()), (1, 1, 0));
                assert_eq!(a.unblocked_count(), 0);
            }
            other => panic!("Layer 3 must assemble the shortlist: {other:?}"),
        }
        // And the readouts come from the target's class rather than from one
        // string for every case: ADSS2 is a metabolic enzyme, so what would
        // show it working is flux, not more abundance.
        assert_eq!(ps.target_class, dr_core::GeneClass::MetabolicEnzyme);
        assert!(
            ps.readouts
                .functional
                .as_ref()
                .expect("a metabolic enzyme has a functional arm")
                .assay
                .contains("flux"),
            "{:?}",
            ps.readouts.functional
        );
        assert_eq!(
            ps.fills(),
            vec![Slot::CompoundToTarget, Slot::TissueContext]
        );
    }
}
