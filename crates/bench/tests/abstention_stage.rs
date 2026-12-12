//! `D-031` — an abstention must say where it stopped.
//! `D-037` — and the per-slot tally must ask the question the reader thinks.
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
//!
//! `D-035` then found that the breakdown itself was answering a narrower
//! question than it appeared to: it counted *empty* slots, so a Slot 4 verdict
//! that existed and **failed** was counted as a filled slot. Emission was
//! correctly blocked; the tally said `slot4 0`. On BM-M011 that hid 36 of 59.
//! And after `D-036` a second population was hidden in the same number: 43 of
//! those 59 candidates were not approved drugs, so most of the slot tally was
//! a tally over things that could never be emitted whatever the evidence said.
//! Both are fixed here, and both are asserted below.

use dr_bench::classify_abstention;
use dr_bench::metrics::{AbstentionStage, DrugCounts};
use dr_core::candidate::{Slot, SlotFailure, SlotReport, SlotState};
use dr_core::compound::{ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus};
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
        age_at_onset: None,
        prior_treatments: vec![],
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
        literature: Default::default(),
        outcomes: Default::default(),
    }
}

/// All four slots filled except `unfilled`.
fn unfilled(unfilled: &[Slot]) -> SlotReport {
    let state = |slot: Slot| {
        if unfilled.contains(&slot) {
            SlotState::Unfilled
        } else {
            SlotState::Filled
        }
    };
    SlotReport {
        target_justification: state(Slot::TargetJustification),
        compound_to_target: state(Slot::CompoundToTarget),
        tissue_context: state(Slot::TissueContext),
        safety_direction: state(Slot::SafetyDirection),
    }
}

/// Three slots filled and Slot 4 filled-but-failed — the state `D-035` could
/// not see. This is what clozapine for epilepsy produces, and what every
/// compound produces when no SPL label was retrieved (`D-034`).
fn slot4_failed(failure: SlotFailure) -> SlotReport {
    let mut r = unfilled(&[]);
    r.safety_direction = SlotState::FilledButFailed { failure };
    r
}

/// Allopurinol's real identity, from its cached SPL label: an approved drug,
/// so it counts toward the eligible population.
/// An approved drug carrying the accession it is given.
///
/// Every name sharing one accession would make this fixture assert that all
/// its drugs are the same drug, which is what the tally's drug count now
/// reads (`D-078`). Deriving one from the name instead is worse: it is the
/// constructor invariant 7 forbids, and it collides on exactly the pair this
/// work exists to keep apart, since `MYCOPHENOLATE SODIUM` and `MYCOPHENOLATE
/// MOFETIL` share their first ten characters. So a caller names the value.
fn approved_drug_with_unii(name: &str, unii: &str) -> CompoundRef {
    CompoundRef::new(
        name,
        RegulatoryStatus::Approved {
            pathway: ApprovalPathway::AbbreviatedNewDrug,
            application_number: "ANDA075798".into(),
            accession: CompoundAccession::unii(unii).unwrap(),
        },
    )
}

/// The default for a fixture that only needs *an* approved drug: a plainly
/// synthetic accession, distinct per test name, named here rather than
/// derived.
fn approved_drug(name: &str) -> CompoundRef {
    let unii = match name {
        "A" => "AAAAAAAAA1",
        "B" => "BBBBBBBBB2",
        "Risky" => "RISKY00001",
        // Likewise already in the tree, in
        // `crates/layer3/tests/fixtures/openfda/clozapine.json`.
        "Clozapine" => "J60AR2IKIC",
        // Not from memory: the value this repository already carries for
        // allopurinol, in `crates/layer3/tests/fixtures/openfda/allopurinol.json`.
        "Allopurinol" | "ALLOPURINOL" => "63CZ7GJN5I",
        other => panic!("give {other} its own accession in this fixture's table"),
    };
    approved_drug_with_unii(name, unii)
}

fn withheld(compound: &str, slots: SlotReport, approved: bool) -> WithheldCandidate {
    WithheldCandidate {
        compound_ref: if approved {
            approved_drug(compound)
        } else {
            // `unresolved` is the honest default for a bare name: a screening
            // library identifier resolves to nothing, by design (invariant 7).
            CompoundRef::unresolved(compound)
        },
        compound: compound.into(),
        target: known::cdkl2().unwrap(),
        source_engine: "test".into(),
        build_error: "withheld".into(),
        // This fixture models no safety pass, and nothing here asserts on the
        // reading. Inventing an `Evaluated` with no flags for a slot that
        // failed would be a verdict with no blocking reason -- `D-035`'s
        // clozapine fixture again.
        safety: dr_core::WithheldSafety::NotRecorded,
        slots,
        isoform_resolution: dr_layer3::isoform::IsoformResolution::Unresolved {
            symbol_queried: "CDKL2".into(),
            reason: "test".into(),
        },
        rationale: "test".into(),
        counter_evidence: Default::default(),
    }
}

/// Approved, so it is in the eligible population. The common case in a test
/// about *evidence*, since an unapproved compound's slot tally says nothing.
fn drug(compound: &str, slots: SlotReport) -> WithheldCandidate {
    withheld(compound, slots, true)
}

/// A withheld record for an approved drug whose accession the caller names —
/// the one question that needs two records to *share* an identity (`D-078`).
fn drug_with_unii(compound: &str, unii: &str, slots: SlotReport) -> WithheldCandidate {
    // Built as unresolved and then given its identity, so a caller naming its
    // own accession does not also have to be in `approved_drug`'s table.
    let mut w = withheld(compound, slots, false);
    w.compound_ref = approved_drug_with_unii(compound, unii);
    w
}

/// A `WithheldCandidate` is a **record**, not a drug: one compound reaches a
/// target through more than one engine, and on the ADSS1 anchor seven drugs
/// each arrive through both IMPDH1 and IMPDH2. `OQ-36` was opened because the
/// tally reported only records, and a reader asking how many drugs were
/// considered was handed one (`D-019`). Both counts are reported now, keyed by
/// accession, so the same drug under two spellings counts once and two
/// accessions count twice.
#[test]
fn the_tally_counts_records_and_drugs_apart() {
    let allopurinol = "63CZ7GJN5I";
    let sirolimus = "W36ZG6FT64";
    let r = report(
        1,
        1,
        vec!["seizure".into()],
        vec![
            drug_with_unii(
                "ALLOPURINOL",
                allopurinol,
                unfilled(&[Slot::CompoundToTarget]),
            ),
            // The same drug, spelled as another source spells it: one record
            // more, no drug more.
            drug_with_unii("Allopurinol", allopurinol, unfilled(&[Slot::TissueContext])),
            drug_with_unii("Sirolimus", sirolimus, unfilled(&[Slot::CompoundToTarget])),
            // Not a drug, so it is a record in `considered` and in neither
            // eligible count (invariant 7).
            withheld("BRD-K18135438", unfilled(&[Slot::CompoundToTarget]), false),
        ],
    );
    match classify_abstention(&r) {
        AbstentionStage::AllWithheld {
            considered,
            eligible,
            drugs,
            ..
        } => {
            assert_eq!((considered, eligible), (4, 3));
            assert_eq!(
                drugs,
                DrugCounts::Counted {
                    considered: 3,
                    eligible: 2
                }
            );
        }
        other => panic!("expected AllWithheld, got {other:?}"),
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
            drug("A", unfilled(&[Slot::CompoundToTarget])),
            drug(
                "B",
                unfilled(&[Slot::CompoundToTarget, Slot::SafetyDirection]),
            ),
        ],
    );
    match classify_abstention(&r) {
        AbstentionStage::AllWithheld {
            considered, slots, ..
        } => {
            assert_eq!(considered, 2);
            assert_eq!(slots.compound_to_target.unfilled, 2);
            assert_eq!(slots.safety_direction.unfilled, 1);
            assert_eq!(slots.target_justification.unfilled, 0);
            assert_eq!(slots.tissue_context.unfilled, 0);
            assert_eq!(
                slots.population, 2,
                "the denominator travels with the counts"
            );
        }
        other => panic!("expected AllWithheld, got {other:?}"),
    }
}

#[test]
fn a_failed_slot_is_counted_against_that_slot_and_not_as_a_fill() {
    // `D-035`, the whole point. Both compounds have four filled slots; both
    // are blocked by Slot 4's verdict. Before this change the breakdown read
    // `slot4 0` and the entry looked as though nothing at all stopped it
    // there.
    let r = report(
        26,
        3,
        vec!["seizure".into()],
        vec![
            drug(
                "Clozapine",
                slot4_failed(SlotFailure::DirectionCheckNotPassed),
            ),
            drug("Risky", slot4_failed(SlotFailure::ProhibitiveRisk)),
        ],
    );
    match classify_abstention(&r) {
        AbstentionStage::AllWithheld { slots, .. } => {
            assert_eq!(
                slots.safety_direction.failed, 2,
                "a verdict that exists and fails is a slot-4 event"
            );
            assert_eq!(
                slots.safety_direction.unfilled, 0,
                "and it is not an absence of a verdict"
            );
            assert_eq!(slots.safety_direction.blocked(), 2);
            // Nothing is missing. A tally that only counts absences has
            // nothing to report about this entry, which is the defect.
            assert_eq!(slots.compound_to_target.blocked(), 0);
            assert_eq!(slots.target_justification.blocked(), 0);
            assert_eq!(slots.tissue_context.blocked(), 0);
        }
        other => panic!("expected AllWithheld, got {other:?}"),
    }
}

#[test]
fn the_slot_tally_is_reported_over_the_eligible_population_as_well() {
    // `D-036` put a second population inside `considered`: compounds that are
    // not approved drugs. Their slot states are real but say nothing about
    // what evidence we are short of, because they would not be emitted with
    // perfect evidence. On BM-M011 they were 43 of 59.
    //
    // Here: one approved drug short of Slot 3, and two screening-library IDs
    // short of Slot 2. A tally over everything says Slot 2 is the binding
    // constraint. A tally over the eligible population says Slot 3 is. Only
    // the second is actionable.
    let r = report(
        26,
        3,
        vec!["seizure".into()],
        vec![
            withheld("Allopurinol", unfilled(&[Slot::TissueContext]), true),
            withheld("BRD-A32241587", unfilled(&[Slot::CompoundToTarget]), false),
            withheld("BRD-K36651625", unfilled(&[Slot::CompoundToTarget]), false),
        ],
    );
    let stage = classify_abstention(&r);
    match &stage {
        AbstentionStage::AllWithheld {
            considered,
            eligible,
            slots,
            eligible_slots,
            ..
        } => {
            assert_eq!(*considered, 3);
            assert_eq!(*eligible, 1);
            assert_eq!(
                stage.not_approved(),
                2,
                "an identity rejection is counted, not folded into a slot"
            );

            // Over everything: Slot 2 dominates, from compounds that are not drugs.
            assert_eq!(slots.population, 3);
            assert_eq!(slots.compound_to_target.unfilled, 2);
            assert_eq!(slots.tissue_context.unfilled, 1);

            // Over the drugs only: Slot 3 is the whole story.
            assert_eq!(eligible_slots.population, 1);
            assert_eq!(eligible_slots.tissue_context.unfilled, 1);
            assert_eq!(
                eligible_slots.compound_to_target.unfilled, 0,
                "the Slot 2 count came entirely from compounds that are not drugs"
            );
        }
        other => panic!("expected AllWithheld, got {other:?}"),
    }
}

#[test]
fn not_approved_is_zero_for_the_stages_that_cannot_have_candidates() {
    // `not_approved()` reads two fields of one variant. A stage with no
    // candidate list must answer 0 rather than panicking or guessing.
    assert_eq!(AbstentionStage::NoTarget.not_approved(), 0);
    assert_eq!(
        AbstentionStage::NoCompound {
            targets_examined: 3
        }
        .not_approved(),
        0
    );
}

#[test]
fn an_underivable_hazard_list_is_flagged_as_our_gap_not_a_finding() {
    // No hazard keyword for this disease => Slot 4 cannot be evaluated for
    // any compound, so it fails closed for all of them (`D-020`). The
    // abstention is then an artifact of our keyword table.
    //
    // Note the slot state: `D-034` made this path *fail* rather than silently
    // pass, so the honest record is a failed Slot 4, not an empty one.
    let r = report(
        26,
        3,
        vec![], // nothing derivable
        vec![drug(
            "A",
            slot4_failed(SlotFailure::DirectionCheckNotPassed),
        )],
    );
    let stage = classify_abstention(&r);
    match &stage {
        AbstentionStage::AllWithheld {
            hazard_keywords_missing,
            slots,
            ..
        } => {
            assert!(*hazard_keywords_missing);
            assert_eq!(slots.safety_direction.failed, 1);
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
        vec![drug(
            "A",
            slot4_failed(SlotFailure::DirectionCheckNotPassed),
        )],
    );
    assert!(!classify_abstention(&r).is_our_gap());
}

#[test]
fn the_earliest_applicable_stage_wins() {
    // A report cannot have withheld candidates without having had targets,
    // but if the counts ever disagree the classifier must not report a later
    // stage than the run actually reached.
    let r = report(
        0,
        0,
        vec![],
        vec![drug("A", unfilled(&[Slot::TissueContext]))],
    );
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
            eligible: 1,
            drugs: DrugCounts::Counted {
                considered: 1,
                eligible: 1,
            },
            slots: Default::default(),
            eligible_slots: Default::default(),
            hazard_keywords_missing: false,
        }
        .label(),
    ];
    let mut sorted = labels.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 3, "labels must not collide: {labels:?}");
}

/// `D-062`: a contradiction is counted as a Slot 2 failure and named apart
/// from the other Slot 2 failure, so the summary shows it.
#[test]
fn a_contradiction_is_counted_as_a_slot_two_failure_and_named() {
    use dr_bench::metrics::SlotTally;
    let filled = SlotState::Filled;
    let report = |slot2| SlotReport {
        target_justification: filled,
        compound_to_target: slot2,
        tissue_context: SlotState::Unfilled,
        safety_direction: filled,
    };
    let reports = [
        report(SlotState::FilledButFailed {
            failure: SlotFailure::ContradictedByLiterature,
        }),
        report(SlotState::FilledButFailed {
            failure: SlotFailure::MeasurandCannotAnswerSlot2,
        }),
        report(SlotState::Unfilled),
    ];
    let t = SlotTally::of(reports.iter());
    assert_eq!(t.counts(Slot::CompoundToTarget).failed, 2);
    assert_eq!(t.counts(Slot::CompoundToTarget).unfilled, 1);
    assert_eq!(t.contradicted, 1);
}
