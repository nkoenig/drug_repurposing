//! `D-031` — an abstention must say where it stopped.
//!
//! The harness used to reduce every abstention to `abstained: true`. Three
//! very different outcomes arrived as that one bit:
//!
//! - Layer 1 ranked no target, so there was nothing to say about the disease;
//! - a target was believed in and no engine could offer it a compound;
//! - compounds existed and the four-slot contract rejected all of them —
//!   which may be the contract working, or may be a hole in our own tables.
//!
//! The third case is why this matters. When no hazard keyword can be derived
//! for a disease, Slot 4 fails closed for *every* compound (`D-020`), so the
//! entry abstains no matter what the evidence says. Counting that as "the
//! pipeline found nothing" would let a gap in a hand-written keyword table
//! masquerade as a finding about the disease, and would make the 100%
//! abstention rate on the generated set unreadable.

use dr_bench::classify_abstention;
use dr_bench::metrics::AbstentionStage;
use dr_core::candidate::Slot;
use dr_core::gene::known;
use dr_layer1::case::{CaseInput, MolecularConsequence, Zygosity};
use dr_layer3::{Layer3Report, WithheldCandidate};

fn case() -> CaseInput {
    CaseInput {
        case_id: "T-1".into(),
        disease_name: "Test disease".into(),
        disease_id: None,
        gene_symbol: "CDKL5".into(),
        variant_hgvs: None,
        consequence: MolecularConsequence::NonsenseOrFrameshiftWithNmd,
        zygosity: Zygosity::Heterozygous,
        sex: None,
        target_tissues: vec!["Brain_Cortex".into()],
        phenotypes_hpo: vec![],
        current_medications_rxnorm: vec![],
    }
}

/// A report with no emissions. Every field that the classifier reads is a
/// parameter, so each test states exactly the situation it is describing.
fn report(
    layer1_targets: usize,
    targets_examined: usize,
    hazard_keywords: Vec<String>,
    withheld: Vec<WithheldCandidate>,
) -> Layer3Report {
    Layer3Report {
        case: case(),
        disease_gene: known::cdkl5().unwrap(),
        hazard_keywords,
        emitted_candidates: vec![],
        withheld_candidates: withheld,
        proposed_screens: vec![],
        layer1_targets,
        targets_examined,
    }
}

fn withheld(compound: &str, missing: Vec<Slot>) -> WithheldCandidate {
    WithheldCandidate {
        // Identity is irrelevant to which slot was unfilled, which is what this
        // file tests; `unresolved` is the honest default for a bare name.
        compound_ref: dr_core::compound::CompoundRef::unresolved(compound),
        compound: compound.into(),
        target: known::cdkl2().unwrap(),
        source_engine: "test".into(),
        build_error: "missing slots".into(),
        missing_slots: missing,
        direction_check_passed: true,
        isoform_resolution: dr_layer3::isoform::IsoformResolution::Unresolved {
            symbol_queried: "CDKL2".into(),
            reason: "test".into(),
        },
        rationale: "test".into(),
        counter_evidence: Default::default(),
    }
}

#[test]
fn no_target_is_distinguished_from_everything_downstream() {
    let r = report(0, 0, vec!["seizure".into()], vec![]);
    assert_eq!(classify_abstention(&r), AbstentionStage::NoTarget);
    assert!(!classify_abstention(&r).is_our_gap());
}

#[test]
fn a_believed_target_with_nothing_to_offer_it_is_its_own_stage() {
    // The pipeline got as far as trusting a paralog and then found no
    // compound at all. That is a statement about our engines' coverage, not
    // about whether the paralog was right.
    let r = report(26, 3, vec!["seizure".into()], vec![]);
    assert_eq!(
        classify_abstention(&r),
        AbstentionStage::NoCompound {
            targets_examined: 3
        }
    );
}

#[test]
fn withheld_candidates_are_counted_per_slot_and_may_miss_several() {
    // Two compounds: one short of slot 2 only, one short of slots 2 and 4.
    // The per-slot counts must not sum to the candidate count.
    let r = report(
        26,
        3,
        vec!["seizure".into()],
        vec![
            withheld("A", vec![Slot::CompoundToTarget]),
            withheld("B", vec![Slot::CompoundToTarget, Slot::SafetyDirection]),
        ],
    );
    match classify_abstention(&r) {
        AbstentionStage::AllWithheld {
            considered,
            missing_target_justification,
            missing_compound_to_target,
            missing_tissue_context,
            missing_safety_direction,
            hazard_keywords_missing,
        } => {
            assert_eq!(considered, 2);
            assert_eq!(missing_compound_to_target, 2);
            assert_eq!(missing_safety_direction, 1);
            assert_eq!(missing_target_justification, 0);
            assert_eq!(missing_tissue_context, 0);
            assert!(!hazard_keywords_missing);
        }
        other => panic!("expected AllWithheld, got {other:?}"),
    }
}

#[test]
fn an_underivable_hazard_list_is_flagged_as_our_gap_not_a_finding() {
    // No hazard keyword for this disease => Slot 4 cannot be evaluated for
    // any compound, so it fails closed for all of them (`D-020`). The
    // abstention is then an artifact of our keyword table.
    let r = report(
        26,
        3,
        vec![], // nothing derivable
        vec![withheld("A", vec![Slot::SafetyDirection])],
    );
    let stage = classify_abstention(&r);
    match &stage {
        AbstentionStage::AllWithheld {
            hazard_keywords_missing,
            missing_safety_direction,
            ..
        } => {
            assert!(*hazard_keywords_missing);
            assert_eq!(*missing_safety_direction, 1);
        }
        other => panic!("expected AllWithheld, got {other:?}"),
    }
    assert!(
        stage.is_our_gap(),
        "an abstention caused by a missing keyword table must be separable \
         from one caused by the evidence"
    );
}

#[test]
fn a_derivable_hazard_list_that_still_blocks_slot_four_is_not_our_gap() {
    // Slot 4 was evaluated and the compound failed it. That is the contract
    // working, and must not be discounted as a table gap.
    let r = report(
        26,
        3,
        vec!["seizure".into()],
        vec![withheld("A", vec![Slot::SafetyDirection])],
    );
    assert!(!classify_abstention(&r).is_our_gap());
}

#[test]
fn the_earliest_applicable_stage_wins() {
    // A report cannot have withheld candidates without having had targets,
    // but if the counts ever disagree the classifier must not report a later
    // stage than the run actually reached.
    let r = report(0, 0, vec![], vec![withheld("A", vec![Slot::TissueContext])]);
    assert_eq!(
        classify_abstention(&r),
        AbstentionStage::NoTarget,
        "no target outranks a stale withheld list"
    );
}

#[test]
fn the_stage_labels_are_distinct() {
    let labels = [
        AbstentionStage::NoTarget.label(),
        AbstentionStage::NoCompound {
            targets_examined: 1,
        }
        .label(),
        AbstentionStage::AllWithheld {
            considered: 1,
            missing_target_justification: 0,
            missing_compound_to_target: 0,
            missing_tissue_context: 0,
            missing_safety_direction: 1,
            hazard_keywords_missing: false,
        }
        .label(),
    ];
    let mut sorted = labels.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 3, "labels must not collide: {labels:?}");
}
