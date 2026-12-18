//! `verify_case` and `build_drugmech_path` on the paths the anchor fixtures
//! do not reach: a Layer 1 abstention, a knowledge-graph row whose Slot 4
//! passed, a pathway comparator with no counter-evidence, a literature hit
//! with no safety verdict, and a mechanism path for a downregulating effect
//! in a case that names no tissue.

use dr_core::candidate::{CandidateBuilder, RiskTier, SafetyVerdict, Slot, SlotFailure};
use dr_core::compound::{ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus};
use dr_core::evidence::{
    ClaimType, Confidence, Direction, Evidence, ExperimentalCondition, Levels, Measurand,
    MeasuredEffect,
};
use dr_core::gene::known;
use dr_core::ids::{EvidenceId, Pmid};
use dr_core::provenance::Provenance;
use dr_core::{GeneClass, L1000Tier};
use dr_layer1::{
    CaseInput, Layer1Report, Layer1Verdict, MolecularConsequence, VariantAssessment, Zygosity,
};
use dr_layer2::kg_prior::{KgPriorReport, KgPriorRow};
use dr_layer2::literature::{
    CounterLiterature, ExtractionFunnel, LiteratureCompoundHit, SourcedRelation,
};
use dr_layer2::pathway::{PathwayDrugCandidate, PathwayReport};
use dr_layer2::signature::TargetSignatureReport;
use dr_layer2::{Layer2Report, TargetCompoundReport};
use dr_layer3::{build_drugmech_path, verify_case};
use dr_sources::pubtator::{Relation, RelationType};
use std::collections::BTreeMap;

fn pmid() -> Provenance {
    Provenance::primary(Pmid::new(38326557).unwrap(), None)
}

fn case(tissues: Vec<String>) -> CaseInput {
    CaseInput {
        case_id: "cdkl5_audit".into(),
        disease_name: "CDKL5 deficiency disorder".into(),
        disease_id: None,
        gene_symbol: "CDKL5".into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::DeletionNoTranscript,
        zygosity: Zygosity::Heterozygous,
        sex: None,
        target_tissues: tissues,
        phenotypes_hpo: vec!["HP:0001250".into()],
        current_medications_rxnorm: vec![],
        age_at_onset: None,
        prior_treatments: vec![],
    }
}

fn evidence(id: &str) -> Evidence {
    Evidence {
        id: EvidenceId::new(id).unwrap(),
        claim: ClaimType::ParalogOf,
        subject: "CDKL2".into(),
        object: "CDKL5".into(),
        provenance: pmid(),
        confidence: Confidence::new(0.8).unwrap(),
        statement: id.into(),
    }
}

fn effect(log2: f64) -> MeasuredEffect {
    MeasuredEffect::new(
        "Allopurinol",
        known::cdkl2().unwrap(),
        log2,
        Measurand::Transcript,
        "NGN2 glutamatergic neurons",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        pmid(),
    )
    .unwrap()
}

fn allopurinol() -> CompoundRef {
    CompoundRef::new(
        "Allopurinol",
        RegulatoryStatus::Approved {
            pathway: ApprovalPathway::AbbreviatedNewDrug,
            application_number: "ANDA075798".into(),
            accession: CompoundAccession::unii("63CZ7GJN5I").unwrap(),
        },
    )
}

fn passed() -> SafetyVerdict {
    SafetyVerdict {
        risk: RiskTier::Low,
        flags: vec![],
        direction_check_passed: true,
        supporting: vec![],
    }
}

#[test]
fn a_mechanism_path_with_no_tissue_and_no_disease_id_says_so_rather_than_inventing_one() {
    let c = case(vec![]);
    let candidate = CandidateBuilder::new(allopurinol(), known::cdkl2().unwrap())
        .target_justification(evidence("slot1"))
        .compound_to_target(effect(-1.0))
        .tissue_context(evidence("slot3"))
        .safety(passed())
        .build()
        .expect("four filled slots and an approved compound");
    let path = build_drugmech_path(&c, &known::cdkl5().unwrap(), &candidate);

    let ids: Vec<&str> = path.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "DRUG:Allopurinol [UNII:63CZ7GJN5I]",
            "NCBIGene:8999",
            "NCBIGene:6792",
            "UBERON:TargetTissue",
            "DISEASE:cdkl5_audit",
        ]
    );
    assert!(
        path.edges[0]
            .predicate
            .starts_with("negatively_regulates_expression (0.50x"),
        "{}",
        path.edges[0].predicate
    );
    // A safety verdict with no supporting record is cited as the verdict
    // itself, not as an empty string.
    assert_eq!(path.edges[3].provenance_citation, "SafetyVerdict");
    assert_eq!(
        path.path_id,
        "drugmech-cdkl5_audit-cdkl2-allopurinol-[unii:63cz7gjn5i]"
    );
}

fn abstained(c: &CaseInput) -> Layer1Report {
    Layer1Report {
        weights: dr_rank::WeightVector::designed(),
        case: c.clone(),
        disease_gene: known::cdkl5().unwrap(),
        variant_assessment: VariantAssessment::evaluate(c, true),
        verdict: Layer1Verdict::Abstained {
            reason: "no usable paralog".into(),
            dropped: vec![],
            would_change_this: vec![],
        },
    }
}

fn layer2() -> Layer2Report {
    let cdkl2 = known::cdkl2().unwrap();
    Layer2Report {
        case_id: "cdkl5_audit".into(),
        disease_name: "CDKL5 deficiency disorder".into(),
        disease_gene: known::cdkl5().unwrap(),
        target_reports: vec![TargetCompoundReport {
            extraction: ExtractionFunnel::not_run(),
            target: cdkl2.clone(),
            target_class: GeneClass::KinaseOrPhosphatase,
            class_source: None,
            direction: Direction::Up,
            slot1_justification: Some(evidence("slot1")),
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
                measured_effect: Some(effect(2.53_f64.log2())),
            }],
            signature_report: TargetSignatureReport {
                target: cdkl2,
                direction: Direction::Up,
                l1000_tier: L1000Tier::Bing,
                l1000_matched_symbol: None,
                l1000_queried: false,
                hits: vec![],
                opposing_measurements: Vec::new(),
                proposed_screen: None,
            },
            slot2_effects: vec![],
            counter_literature: CounterLiterature::NotSearched,
        }],
        pathway_report: Some(PathwayReport {
            seed_symbol: "CDKL5".into(),
            seed_ensembl_id: "ENSG00000008086".into(),
            pathways: vec![],
            inspected_nodes: vec![],
            drug_candidates: vec![PathwayDrugCandidate {
                compound: "D-ribose".into(),
                chembl_id: "CHEMBL1236590".into(),
                max_clinical_stage: "PHASE_2".into(),
                action_type: "SUBSTRATE".into(),
                mechanism_of_action: "PRPP precursor".into(),
                pathway_node_symbol: "PRPS1".into(),
                pathway_node_ensembl: "ENSG00000147224".into(),
                node_relationship: "purine salvage partner".into(),
                provenance: pmid(),
            }],
        }),
        kg_prior_report: Some(KgPriorReport {
            total_drugs_scored: 7957,
            promiscuous_hubs_flagged: 0,
            collapsed_embeddings_flagged: 0,
            top_indications: vec![KgPriorRow {
                rank: 2,
                drug_id: "DB00437".into(),
                drug: "Allopurinol".into(),
                score: 2.0,
                percentile: 99.9,
                promiscuous_hub: false,
                collapsed_embedding: false,
                adjusted_score: 2.0,
            }],
            top_contraindications: vec![],
            audited_compounds: vec![],
        }),
    }
}

#[test]
fn each_engine_audit_is_withheld_for_its_own_reason() {
    let c = case(vec!["Brain_Cortex".into()]);
    let l1 = abstained(&c);
    let mut identities = BTreeMap::new();
    identities.insert("ALLOPURINOL".to_string(), allopurinol());
    // Slot 4 passed for the knowledge-graph pair and was never run for the
    // literature pair.
    let mut safety = BTreeMap::new();
    safety.insert(("ALLOPURINOL".to_string(), "CDKL5".to_string()), passed());

    let l3 = verify_case(
        &l1,
        &layer2(),
        &safety,
        &identities,
        &dr_core::transfer::TransferPolicy::NotSet,
        &dr_layer3::exposure::LabelPeaks::NotAsked,
    );

    // Layer 1 abstained: no targets ranked, one examined by the Layer 2 report.
    assert_eq!(l3.layer1_targets, 0);
    assert_eq!(l3.targets_examined, 1);
    assert!(l3.emitted_candidates.is_empty());

    // The literature hit has three slots and no safety verdict: that is the
    // one unfilled slot, not a failure.
    let lit = l3
        .withheld_candidates
        .iter()
        .find(|w| w.source_engine == "Engine L (Literature)")
        .expect("literature hit withheld");
    assert_eq!(lit.slots.unfilled(), vec![Slot::SafetyDirection]);
    assert!(lit.slots.failed().is_empty());

    // A pathway comparator with no counter-evidence says it bypasses the
    // disease gene rather than upregulating a paralog.
    let ribose = l3
        .withheld_candidates
        .iter()
        .find(|w| w.compound == "D-ribose")
        .expect("pathway comparator withheld");
    assert_eq!(ribose.source_engine, "Engine P (Pathway -> PRPS1)");
    assert!(
        ribose.rationale.contains("bypasses CDKL5"),
        "{}",
        ribose.rationale
    );
    assert!(!ribose.compound_ref.is_emittable());

    // A knowledge-graph row that passed Slot 4 is still barred from Slot 2,
    // and its reason does not claim a failed direction check.
    let kg = l3
        .withheld_candidates
        .iter()
        .find(|w| w.source_engine == "Engine K (TxGNN rank #2)")
        .expect("KG row withheld");
    assert!(kg.slots.safety_direction.is_filled());
    assert!(kg.slots.compound_to_target.is_unfilled());
    assert!(
        kg.rationale
            .contains("structurally barred from filling Slot 2 (CompoundToTarget)"),
        "{}",
        kg.rationale
    );
    assert!(!kg.rationale.contains("FAILED"), "{}", kg.rationale);
}

#[test]
fn a_literature_hit_outnumbered_by_opposing_relations_fails_slot_two_and_says_so() {
    // `D-062`: 4 publications against the route, 1 for it.
    let relation = |relation: RelationType, publications: u32| SourcedRelation {
        relation: Relation {
            relation,
            source: "@CHEMICAL_Allopurinol".into(),
            target: "@GENE_CDKL2".into(),
            publications,
        },
        provenance: pmid(),
    };
    let mut l2 = layer2();
    l2.target_reports[0].counter_literature = CounterLiterature::Searched {
        supporting: vec![relation(RelationType::PositiveCorrelate, 1)],
        opposing: vec![relation(RelationType::NegativeCorrelate, 4)],
    };
    let c = case(vec!["Brain_Cortex".into()]);
    let mut identities = BTreeMap::new();
    identities.insert("ALLOPURINOL".to_string(), allopurinol());
    let mut safety = BTreeMap::new();
    safety.insert(("ALLOPURINOL".to_string(), "CDKL2".to_string()), passed());

    let l3 = verify_case(
        &abstained(&c),
        &l2,
        &safety,
        &identities,
        &dr_core::transfer::TransferPolicy::NotSet,
        &dr_layer3::exposure::LabelPeaks::NotAsked,
    );
    assert!(l3.emitted_candidates.is_empty());
    let lit = l3
        .withheld_candidates
        .iter()
        .find(|w| w.source_engine == "Engine L (Literature)")
        .expect("literature hit withheld");
    // A failure of Slot 2, not an absence: the effect size was in hand.
    assert_eq!(
        lit.slots.failed(),
        vec![(
            Slot::CompoundToTarget,
            SlotFailure::ContradictedByLiterature
        )]
    );
    assert!(lit.slots.unfilled().is_empty());
    assert!(lit.counter_evidence.has_contradiction());
    assert!(
        lit.rationale.starts_with(
            "Withheld on Slot 2 (CompoundToTarget): more publications report the opposite direction"
        ),
        "{}",
        lit.rationale
    );
}
