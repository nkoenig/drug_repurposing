//! `D-067`: a tumour-line L1000 hit carried to a brain case at `D-063`'s
//! measured weight fills Slot 3 only when the run's threshold admits it.
//! Below the threshold, or with none set, Slot 3 fails and the drug becomes a
//! screen lead. A Slot 3 measured in the case's own tissue is never replaced.
//!
//! The literature candidate takes Slot 3 from Engine S's evidence for the same
//! drug and target, because a tumour-line L1000 hit has no amount and so can
//! never fill Slot 2 itself.

use dr_core::candidate::{RiskTier, SafetyVerdict, Slot, SlotFailure};
use dr_core::compound::{ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus};
use dr_core::evidence::{
    ClaimType, Confidence, Direction, Evidence, ExperimentalCondition, Levels, Measurand,
    MeasuredEffect,
};
use dr_core::gene::known;
use dr_core::ids::{EvidenceId, Pmid};
use dr_core::provenance::{DbSource, Provenance};
use dr_core::tissue::Tissue;
use dr_core::transfer::{
    TissueBasis, TransferBasis, TransferDecision, TransferPolicy, TransferThreshold,
    TransferredTissue, measured_weight,
};
use dr_core::{GeneClass, L1000Tier};
use dr_layer1::{
    CaseInput, Layer1Report, Layer1Verdict, MolecularConsequence, VariantAssessment, Zygosity,
};
use dr_layer2::literature::{CounterLiterature, ExtractionFunnel, LiteratureCompoundHit};
use dr_layer2::replication::TissueReplication;
use dr_layer2::signature::{
    EffectEvidence, SignatureCompoundHit, SignatureSourceKind, TargetSignatureReport,
};
use dr_layer2::transfer::TransferEvidence;
use dr_layer2::{Layer2Report, TargetCompoundReport};
use dr_layer3::{Layer3Report, verify_case};
use dr_sources::pubtator::RelationType;
use std::collections::BTreeMap;

fn pmid() -> Provenance {
    Provenance::primary(Pmid::new(38326557).unwrap(), None)
}

fn case() -> CaseInput {
    CaseInput {
        case_id: "transfer_fixture".into(),
        disease_name: "CDKL5 deficiency disorder".into(),
        disease_id: None,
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
    }
}

fn layer1(c: &CaseInput) -> Layer1Report {
    Layer1Report {
        weights: dr_rank::WeightVector::designed(),
        case: c.clone(),
        disease_gene: known::cdkl5().unwrap(),
        variant_assessment: VariantAssessment::evaluate(c, true),
        verdict: Layer1Verdict::Abstained {
            reason: "fixture".into(),
            dropped: vec![],
            would_change_this: vec![],
        },
    }
}

fn slot1() -> Evidence {
    Evidence {
        id: EvidenceId::new("slot1").unwrap(),
        claim: ClaimType::ParalogOf,
        subject: "CDKL2".into(),
        object: "CDKL5".into(),
        provenance: pmid(),
        confidence: Confidence::new(0.8).unwrap(),
        statement: "slot1".into(),
    }
}

/// A literature effect measured in `system`.
fn literature_effect(system: &str) -> MeasuredEffect {
    MeasuredEffect::new(
        "Allopurinol",
        known::cdkl2().unwrap(),
        1.0,
        Measurand::Transcript,
        system,
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        pmid(),
    )
    .unwrap()
}

fn brain_one_line() -> TransferredTissue {
    TransferredTissue {
        from_cell_lines: vec!["A549".into()],
        transfer: measured_weight(Tissue::Brain, TransferBasis::OneTumourLine).unwrap(),
    }
}

fn layer2(literature_system: &str) -> Layer2Report {
    let cdkl2 = known::cdkl2().unwrap();
    let tumour_hit = SignatureCompoundHit {
        compound: "allopurinol".into(),
        source_kind: SignatureSourceKind::SigComLincsL1000,
        cell_line_or_model: "A549".into(),
        dose: Some("10 uM".into()),
        timepoint: Some("24 h".into()),
        tissue_matched: false,
        effect: EffectEvidence::DirectionOnly {
            direction: Direction::Up,
            statistic: "fixture: A549 rank in the extreme 5%".into(),
            provenance: Provenance::database(
                DbSource::SigComLincs,
                "fixture-signature",
                chrono::Utc::now(),
            ),
        },
        tissue_replication: TissueReplication::NotApplicable,
        transfer: TransferEvidence::Weighted(brain_one_line()),
    };
    Layer2Report {
        case_id: "transfer_fixture".into(),
        disease_name: "CDKL5 deficiency disorder".into(),
        disease_gene: known::cdkl5().unwrap(),
        target_reports: vec![TargetCompoundReport {
            extraction: ExtractionFunnel::not_run(),
            target: cdkl2.clone(),
            target_class: GeneClass::KinaseOrPhosphatase,
            class_source: None,
            direction: Direction::Up,
            slot1_justification: Some(slot1()),
            literature_hits: vec![LiteratureCompoundHit {
                compound: "Allopurinol".into(),
                chemical_entity_id: "@CHEMICAL_Allopurinol".into(),
                target: cdkl2.clone(),
                direction: Direction::Up,
                relation_type: RelationType::PositiveCorrelate,
                matched_gene_symbol: "CDKL2".into(),
                isoform_resolved: true,
                isoform_note: "inline NCBIGene:8999".into(),
                papers: vec![],
                measured_effect: Some(literature_effect(literature_system)),
            }],
            signature_report: TargetSignatureReport {
                target: cdkl2,
                direction: Direction::Up,
                l1000_tier: L1000Tier::Landmark,
                l1000_matched_symbol: None,
                l1000_queried: true,
                hits: vec![tumour_hit],
                opposing_measurements: Vec::new(),
                proposed_screen: None,
            },
            slot2_effects: vec![],
            counter_literature: CounterLiterature::NotSearched,
        }],
        pathway_report: None,
        kg_prior_report: None,
    }
}

fn run(literature_system: &str, policy: TransferPolicy) -> Layer3Report {
    let c = case();
    let allopurinol = CompoundRef::new(
        "Allopurinol",
        RegulatoryStatus::Approved {
            pathway: ApprovalPathway::AbbreviatedNewDrug,
            application_number: "ANDA075798".into(),
            accession: CompoundAccession::unii("63CZ7GJN5I").unwrap(),
        },
    );
    let identities = BTreeMap::from([("ALLOPURINOL".to_string(), allopurinol)]);
    let passed = SafetyVerdict {
        risk: RiskTier::Low,
        flags: vec![],
        direction_check_passed: true,
        supporting: vec![],
    };
    let safety = BTreeMap::from([(("ALLOPURINOL".to_string(), "CDKL2".to_string()), passed)]);
    verify_case(
        &layer1(&c),
        &layer2(literature_system),
        &safety,
        &identities,
        &policy,
        &dr_layer3::exposure::LabelPeaks::NotAsked,
    )
}

fn threshold(v: f64) -> TransferPolicy {
    TransferPolicy::Threshold {
        at_least: TransferThreshold::new(v).unwrap(),
    }
}

fn literature_withheld(l3: &Layer3Report) -> &dr_layer3::WithheldCandidate {
    l3.withheld_candidates
        .iter()
        .find(|w| w.source_engine == "Engine L (Literature)")
        .expect("literature candidate withheld")
}

#[test]
fn with_no_threshold_the_transfer_fails_slot_three_and_becomes_a_screen_lead() {
    let l3 = run("HEK293 cells", TransferPolicy::NotSet);
    assert!(l3.emitted_candidates.is_empty());
    let lit = literature_withheld(&l3);
    assert_eq!(
        lit.slots.failed(),
        vec![(Slot::TissueContext, SlotFailure::TransferThresholdNotSet)]
    );
    assert!(lit.build_error.starts_with("Slot 3"), "{}", lit.build_error);

    let screen = l3
        .proposed_screens
        .iter()
        .find(|s| s.target.symbol() == "CDKL2")
        .expect("a screen carries the lead");
    assert_eq!(
        screen.transfer_leads.len(),
        1,
        "one lead per drug and target"
    );
    assert_eq!(
        screen.transfer_leads[0].decision,
        TransferDecision::ThresholdNotSet
    );
    assert_eq!(screen.transfer_leads[0].transferred, brain_one_line());
}

#[test]
fn below_the_threshold_the_transfer_fails_slot_three_and_names_the_threshold() {
    let l3 = run("HEK293 cells", threshold(0.05));
    assert!(l3.emitted_candidates.is_empty());
    assert_eq!(
        literature_withheld(&l3).slots.failed(),
        vec![(Slot::TissueContext, SlotFailure::TransferBelowThreshold)]
    );
    let lead = &l3.proposed_screens[0].transfer_leads[0];
    assert_eq!(
        lead.decision,
        TransferDecision::BelowThreshold { threshold: 0.05 }
    );
}

#[test]
fn at_the_threshold_the_candidate_is_emitted_labelled_with_its_transfer() {
    let l3 = run("HEK293 cells", threshold(0.020));
    assert_eq!(l3.emitted_candidates.len(), 1);
    let vc = &l3.emitted_candidates[0];
    let TissueBasis::Transferred(t) = vc.candidate.tissue_basis() else {
        panic!("expected a transferred Slot 3");
    };
    assert_eq!(t, &brain_one_line());
    assert_eq!(vc.candidate.tissue_context().confidence.get(), 0.020);
    // Reasoned from a measurement in another tissue, so the candidate says
    // it rests on inference.
    assert!(vc.candidate.tissue_context().provenance.is_inferred());
    assert!(vc.rests_on_inference);
    assert!(
        l3.proposed_screens
            .iter()
            .all(|s| s.transfer_leads.is_empty())
    );
}

#[test]
fn a_slot_three_measured_in_the_case_tissue_is_not_replaced_by_a_transfer() {
    let l3 = run(
        "Human iPSC-derived NGN2 glutamatergic neurons",
        TransferPolicy::NotSet,
    );
    assert_eq!(l3.emitted_candidates.len(), 1);
    assert_eq!(
        l3.emitted_candidates[0].candidate.tissue_basis(),
        &TissueBasis::Matched
    );
    assert!(
        l3.proposed_screens
            .iter()
            .all(|s| s.transfer_leads.is_empty())
    );
}
