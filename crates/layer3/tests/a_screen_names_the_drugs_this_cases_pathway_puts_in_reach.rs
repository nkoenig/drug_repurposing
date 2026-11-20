//! A proposed screen's shortlist is the drugs considered for *that target*,
//! and the case's pathway comparators are a second population printed beside
//! it (`D-079`).
//!
//! The defect this is the regression test for: blinded, the CDKL5 anchor
//! proposes a CDKL2 screen whose shortlist is four cytotoxics and a kinase
//! inhibitor -- the compounds PubTator associates with CDKL2 -- while the same
//! report places allopurinol on XDH in this case's own pathway and the screen
//! says nothing about it. Nothing measured allopurinol against CDKL2 in any
//! public source (`D-046`, `D-057`), so it cannot be on the shortlist; a
//! screen proposal that cannot name the drug the bench is actually screening
//! is `D-050`'s class in the one output that can change a case.

use dr_core::candidate::{RiskTier, SafetyVerdict, Slot};
use dr_core::compound::{ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus};
use dr_core::evidence::{ClaimType, Confidence, Direction, Evidence};
use dr_core::gene::known;
use dr_core::ids::{EvidenceId, Pmid};
use dr_core::provenance::Provenance;
use dr_core::screen::Shortlist;
use dr_core::{GeneClass, L1000Tier};
use dr_layer1::{
    CaseInput, Layer1Report, Layer1Verdict, MolecularConsequence, VariantAssessment, Zygosity,
};
use dr_layer2::literature::{CounterLiterature, ExtractionFunnel, LiteratureCompoundHit};
use dr_layer2::pathway::{PathwayDrugCandidate, PathwayReport};
use dr_layer2::signature::{ProposedScreen, TargetSignatureReport};
use dr_layer2::{Layer2Report, TargetCompoundReport};
use dr_layer3::verify_case;
use dr_sources::pubtator::RelationType;
use std::collections::BTreeMap;

fn pmid() -> Provenance {
    Provenance::primary(Pmid::new(38326557).unwrap(), None)
}

fn approved(name: &str, unii: &str, anda: &str) -> CompoundRef {
    CompoundRef::new(
        name,
        RegulatoryStatus::Approved {
            pathway: ApprovalPathway::AbbreviatedNewDrug,
            application_number: anda.into(),
            accession: CompoundAccession::unii(unii).unwrap(),
        },
    )
}

fn case() -> CaseInput {
    CaseInput {
        case_id: "cdkl5_comparators".into(),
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
        case: c.clone(),
        disease_gene: known::cdkl5().unwrap(),
        variant_assessment: VariantAssessment::evaluate(c, true),
        verdict: Layer1Verdict::Abstained {
            reason: "fixture: Layer 2 is supplied directly".into(),
            dropped: vec![],
            would_change_this: vec![],
        },
        weights: dr_rank::WeightVector::designed(),
    }
}

/// One Layer 2 report: a CDKL2 target with a literature hit that cannot be
/// emitted, a proposed screen for that target, and a pathway report naming
/// three XDH comparators of which one is an approved drug.
fn layer2() -> Layer2Report {
    let cdkl2 = known::cdkl2().unwrap();
    let screen = ProposedScreen::for_transfer_leads(
        cdkl2.clone(),
        Direction::Up,
        GeneClass::KinaseOrPhosphatase,
        &["Brain_Cortex".to_string()],
    );
    Layer2Report {
        case_id: "cdkl5_comparators".into(),
        disease_name: "CDKL5 deficiency disorder".into(),
        disease_gene: known::cdkl5().unwrap(),
        target_reports: vec![TargetCompoundReport {
            extraction: ExtractionFunnel::not_run(),
            target: cdkl2.clone(),
            target_class: GeneClass::KinaseOrPhosphatase,
            class_source: None,
            direction: Direction::Up,
            slot1_justification: Some(Evidence {
                id: EvidenceId::new("slot1").unwrap(),
                claim: ClaimType::ParalogOf,
                subject: "CDKL2".into(),
                object: "CDKL5".into(),
                provenance: pmid(),
                confidence: Confidence::new(0.8).unwrap(),
                statement: "compensating paralog".into(),
            }),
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
                // A relation with no magnitude, which is the state every
                // eligible candidate in this project is in (`D-031`).
                measured_effect: None,
            }],
            signature_report: TargetSignatureReport {
                target: cdkl2,
                direction: Direction::Up,
                l1000_tier: L1000Tier::Bing,
                l1000_matched_symbol: None,
                l1000_queried: false,
                hits: vec![],
                proposed_screen: Some(screen),
            },
            slot2_effects: vec![],
            counter_literature: CounterLiterature::NotSearched,
        }],
        pathway_report: Some(PathwayReport {
            seed_symbol: "CDKL5".into(),
            seed_ensembl_id: "ENSG00000008086".into(),
            pathways: vec![],
            inspected_nodes: vec![],
            drug_candidates: vec![
                PathwayDrugCandidate {
                    compound: "Allopurinol".into(),
                    chembl_id: "CHEMBL1467".into(),
                    max_clinical_stage: "APPROVED".into(),
                    action_type: "INHIBITOR".into(),
                    mechanism_of_action: "Xanthine dehydrogenase inhibitor".into(),
                    pathway_node_symbol: "XDH".into(),
                    pathway_node_ensembl: "ENSG00000158125".into(),
                    node_relationship: "purine catabolism".into(),
                    provenance: pmid(),
                },
                // The same drug reached through a second node: one row, by
                // `identity_key()` (`D-078`).
                PathwayDrugCandidate {
                    compound: "Allopurinol".into(),
                    chembl_id: "CHEMBL1467".into(),
                    max_clinical_stage: "APPROVED".into(),
                    action_type: "INHIBITOR".into(),
                    mechanism_of_action: "Xanthine dehydrogenase inhibitor".into(),
                    pathway_node_symbol: "XDH2".into(),
                    pathway_node_ensembl: "ENSG00000000000".into(),
                    node_relationship: "purine catabolism".into(),
                    provenance: pmid(),
                },
                // Resolves to nothing, so invariant 7 counts it and the list
                // does not name it -- the same rule as the shortlist's.
                PathwayDrugCandidate {
                    compound: "Topiroxostat".into(),
                    chembl_id: "CHEMBL1098659".into(),
                    max_clinical_stage: "PHASE_3".into(),
                    action_type: "INHIBITOR".into(),
                    mechanism_of_action: "Xanthine dehydrogenase inhibitor".into(),
                    pathway_node_symbol: "XDH".into(),
                    pathway_node_ensembl: "ENSG00000158125".into(),
                    node_relationship: "purine catabolism".into(),
                    provenance: pmid(),
                },
            ],
        }),
        kg_prior_report: None,
    }
}

fn passed() -> SafetyVerdict {
    SafetyVerdict {
        risk: RiskTier::Moderate,
        flags: vec![],
        direction_check_passed: true,
        supporting: vec![],
    }
}

#[test]
fn the_screen_lists_the_cases_pathway_comparators_apart_from_its_own_shortlist() {
    let c = case();
    let l1 = layer1(&c);
    let mut identities = BTreeMap::new();
    identities.insert(
        "ALLOPURINOL".to_string(),
        approved("Allopurinol", "63CZ7GJN5I", "ANDA075798"),
    );
    identities.insert(
        "CYTARABINE".to_string(),
        approved("Cytarabine", "04079A1RDZ", "ANDA206190"),
    );
    let mut safety = BTreeMap::new();
    safety.insert(("CYTARABINE".to_string(), "CDKL2".to_string()), passed());

    let l3 = verify_case(
        &l1,
        &layer2(),
        &safety,
        &identities,
        &dr_core::transfer::TransferPolicy::NotSet,
    );

    assert!(l3.emitted_candidates.is_empty());
    assert_eq!(l3.proposed_screens.len(), 1);
    let Shortlist::Assembled(a) = &l3.proposed_screens[0].shortlist else {
        panic!("Layer 3 assembles the shortlist");
    };

    // The shortlist is what was considered for CDKL2: one drug, blocked by
    // the two slots no public source fills for this project.
    assert_eq!(a.considered, 1);
    assert_eq!(a.not_approved, 0);
    assert_eq!(a.entries.len(), 1);
    assert_eq!(a.entries[0].compound.name(), "Cytarabine");
    assert_eq!(
        a.entries[0].blocked_by,
        vec![Slot::CompoundToTarget, Slot::TissueContext]
    );

    // Allopurinol is **not** on it and must not be: nothing considered it for
    // CDKL2, so it has no slot record to be one screen away from.
    assert!(!a.entries.iter().any(|e| e.compound.name() == "Allopurinol"));

    // It is a comparator, once, with the node that put it there.
    let comp = &a.comparators;
    assert_eq!(comp.considered, 3);
    assert_eq!(comp.not_approved, 1);
    assert_eq!(comp.not_approved_by_kind.get("unresolved"), Some(&1));
    assert_eq!(comp.entries.len(), 1);
    assert_eq!(comp.entries[0].compound.name(), "Allopurinol");
    // Both nodes it was surfaced on, sorted, so this line does not depend on
    // the order Open Targets answered in.
    assert_eq!(comp.entries[0].pathway_nodes, vec!["XDH", "XDH2"]);
    assert_eq!(comp.entries[0].mechanisms.len(), 1);
    assert!(comp.entries[0].mechanisms[0].contains("Xanthine dehydrogenase"));

    // And the two populations do not mix: the shortlist's own counts and the
    // figure that says what running the screen buys are untouched by it
    // (`D-019`). `unblocked_count` is 1 because cytarabine's two blocking
    // slots are the two this screen fills -- a comparator can never be
    // counted there, because it has no blocking slots at all.
    assert_eq!(a.unblocked_count(), 1);
}

#[test]
fn a_case_with_no_pathway_report_has_no_comparators_rather_than_an_unassembled_list() {
    let c = case();
    let l1 = layer1(&c);
    let mut l2 = layer2();
    l2.pathway_report = None;
    let mut identities = BTreeMap::new();
    identities.insert(
        "CYTARABINE".to_string(),
        approved("Cytarabine", "04079A1RDZ", "ANDA206190"),
    );

    let l3 = verify_case(
        &l1,
        &l2,
        &BTreeMap::new(),
        &identities,
        &dr_core::transfer::TransferPolicy::NotSet,
    );
    let Shortlist::Assembled(a) = &l3.proposed_screens[0].shortlist else {
        panic!("Layer 3 assembles the shortlist");
    };
    assert!(a.comparators.nothing_surfaced());
    assert_eq!(a.comparators.considered, 0);
    // The shortlist is still assembled, so the empty comparator list is a
    // claim about this case and not about whether Layer 3 ran.
    assert_eq!(a.entries.len(), 1);
}
