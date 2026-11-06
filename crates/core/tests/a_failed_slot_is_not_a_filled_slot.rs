//! `D-035` / `D-037` — the three states of a slot.
//!
//! The gate was never wrong. `CandidateBuilder::build` has refused a failed
//! safety verdict since `D-020`, and still does. What was wrong was the
//! *report*: `missing()` asked `self.safety.is_none()`, so a verdict that
//! existed and failed counted as a filled slot. Emission was blocked and the
//! abstention breakdown said `slot4 0`.
//!
//! Measured on BM-M011 before the fix: 36 of 59 withheld candidates had a
//! failed direction check and **none** was reported against Slot 4.
//!
//! That is a different defect from the six before it. `D-028` discarded inputs,
//! `D-032` compared incomparable strings, `D-033` substituted one statistic for
//! another, `D-034` skipped a check entirely. Here the check ran, returned the
//! right answer, blocked the right candidate — and the answer was dropped on
//! the way to the reader. So these tests assert the *reporting* contract, not
//! the gate: that every way of blocking a slot is visible as that slot's own
//! event, and that only `Filled` satisfies invariant 1.

use dr_core::candidate::{
    CandidateBuilder, MissingSlots, RiskTier, SafetyVerdict, Slot, SlotFailure, SlotState,
};
use dr_core::compound::{ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus};
use dr_core::evidence::{
    ClaimType, Confidence, Evidence, ExperimentalCondition, Levels, Measurand, MeasuredEffect,
};
use dr_core::gene::known;
use dr_core::ids::{EvidenceId, Pmid};
use dr_core::provenance::Provenance;
use dr_core::{BuildError, SlotReport};

fn ev(id: &str) -> Evidence {
    Evidence {
        id: EvidenceId::new(id).unwrap(),
        claim: ClaimType::ParalogOf,
        subject: "CDKL2".into(),
        object: "CDKL5".into(),
        provenance: Provenance::primary(Pmid::new(38326557).unwrap(), None),
        confidence: Confidence::new(0.8).unwrap(),
        statement: "CDKL2 is a paralog of CDKL5".into(),
    }
}

fn effect() -> MeasuredEffect {
    MeasuredEffect::new(
        "Allopurinol",
        known::cdkl2().unwrap(),
        2.53_f64.log2(),
        Measurand::Transcript,
        "NGN2 glutamatergic neurons",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        Provenance::primary(Pmid::new(38326557).unwrap(), Some("Rarebase".into())),
    )
    .unwrap()
}

/// Allopurinol as the live pipeline resolves it: UNII `63CZ7GJN5I`, approved
/// under `ANDA075798`, both read from its real cached SPL label.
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

fn verdict(risk: RiskTier, direction_check_passed: bool) -> SafetyVerdict {
    SafetyVerdict {
        risk,
        flags: vec![],
        direction_check_passed,
        supporting: vec![],
    }
}

/// Three slots filled, Slot 4 left to the caller.
fn three_slots(compound: CompoundRef) -> CandidateBuilder {
    CandidateBuilder::new(compound, known::cdkl2().unwrap())
        .target_justification(ev("ev-1"))
        .compound_to_target(effect())
        .tissue_context(ev("ev-2"))
}

#[test]
fn a_failed_direction_check_is_filled_but_failed_and_not_unfilled() {
    // Clozapine for an epileptic encephalopathy: the label was read, it warns
    // about seizures, the verdict exists and says no.
    let b = three_slots(allopurinol()).safety(verdict(RiskTier::Moderate, false));
    let report = b.slot_report();

    assert_eq!(
        report.safety_direction,
        SlotState::FilledButFailed {
            failure: SlotFailure::DirectionCheckNotPassed
        }
    );
    assert!(
        report.unfilled().is_empty(),
        "nothing is missing here; a verdict was retrieved and it failed"
    );
    assert_eq!(
        report.failed(),
        vec![(Slot::SafetyDirection, SlotFailure::DirectionCheckNotPassed)]
    );
    assert_eq!(
        report.blocked().len(),
        1,
        "and it still blocks, which `unfilled()` alone could never show"
    );
    assert!(!report.all_filled());

    // The gate is unchanged: this was always refused, under its own error.
    assert_eq!(b.build().unwrap_err(), BuildError::DirectionCheckFailed);
}

#[test]
fn a_prohibitive_risk_tier_is_also_a_slot_four_failure() {
    // Prohibitive risk is Slot 4's own answer, negative. It is not a missing
    // slot and it is not a separate kind of thing from a failed direction
    // check -- both are "the safety question was asked and came back no".
    let b = three_slots(allopurinol()).safety(verdict(RiskTier::Prohibitive, true));
    let report = b.slot_report();

    assert_eq!(
        report.safety_direction,
        SlotState::FilledButFailed {
            failure: SlotFailure::ProhibitiveRisk
        }
    );
    assert!(report.unfilled().is_empty());
    assert_eq!(b.build().unwrap_err(), BuildError::ProhibitiveRisk);
}

#[test]
fn a_prohibitive_tier_outranks_a_failed_direction_check_in_both_places() {
    // When both are true the slot report and `build()` must name the same
    // one, or a reader correlating the two gets a contradiction.
    let b = three_slots(allopurinol()).safety(verdict(RiskTier::Prohibitive, false));
    assert_eq!(
        b.slot_report().safety_direction.failure(),
        Some(SlotFailure::ProhibitiveRisk)
    );
    assert_eq!(b.build().unwrap_err(), BuildError::ProhibitiveRisk);
}

#[test]
fn no_safety_verdict_at_all_is_unfilled_and_not_failed() {
    // The other half of the distinction. `D-034`'s missing label produces a
    // verdict that fails; a slot nobody even tried to fill produces this.
    // Conflating them would re-create the defect in the opposite direction:
    // "we have no information" reported as "the drug is unsafe".
    let report = three_slots(allopurinol()).slot_report();

    assert_eq!(report.safety_direction, SlotState::Unfilled);
    assert!(
        report.failed().is_empty(),
        "no verdict is not a failed verdict"
    );
    assert_eq!(report.unfilled(), vec![Slot::SafetyDirection]);
    assert_eq!(
        three_slots(allopurinol()).build().unwrap_err(),
        BuildError::Missing(MissingSlots(vec![Slot::SafetyDirection]))
    );
}

#[test]
fn only_filled_satisfies_the_contract() {
    // Invariant 1 in the type: three states, one of which permits emission.
    assert!(SlotState::Filled.is_filled());
    assert!(!SlotState::Unfilled.is_filled());
    assert!(
        !SlotState::FilledButFailed {
            failure: SlotFailure::DirectionCheckNotPassed
        }
        .is_filled(),
        "a failed slot must never count as filled -- that was the whole of D-035"
    );

    // And the two blocking states are not each other.
    assert!(SlotState::Unfilled.is_unfilled());
    assert!(
        !SlotState::FilledButFailed {
            failure: SlotFailure::ProhibitiveRisk
        }
        .is_unfilled()
    );
    assert_eq!(SlotState::Unfilled.failure(), None);
    assert_eq!(SlotState::Filled.failure(), None);
}

#[test]
fn every_slot_appears_in_a_report_exactly_once() {
    // `SlotReport` has four named fields rather than a `Vec` so that a slot
    // cannot be left out of a report by forgetting to push it. This asserts
    // the accessor agrees with the fields, which is what would break if a
    // fifth slot were ever bolted on.
    let r = three_slots(allopurinol())
        .safety(verdict(RiskTier::Low, true))
        .slot_report();

    let all = r.all();
    assert_eq!(all.len(), 4);
    for (slot, state) in all {
        assert_eq!(r.state(slot), state, "state({slot}) disagrees with all()");
    }
    let mut slots: Vec<Slot> = all.iter().map(|(s, _)| *s).collect();
    slots.sort_unstable();
    slots.dedup();
    assert_eq!(slots.len(), 4, "a slot is reported twice or not at all");
    assert!(r.all_filled());
}

#[test]
fn an_unapproved_compound_blocks_no_slot() {
    // Invariant 7's half of the same separation. A screening-library ID with
    // complete evidence has four filled slots and is still not emittable --
    // so it must be counted as its own population (`D-037`), never as a slot.
    let b =
        three_slots(CompoundRef::unresolved("BRD-A32241587")).safety(verdict(RiskTier::Low, true));
    let report = b.slot_report();

    assert!(report.all_filled(), "the evidence is complete");
    assert!(report.blocked().is_empty());
    assert!(matches!(
        b.build().unwrap_err(),
        BuildError::NotApproved { .. }
    ));
}

#[test]
fn the_report_renders_both_blocking_states_distinguishably() {
    // A reader of a report must be able to tell the two apart without
    // consulting the source. `D-035` survived review because `slot4 0` read
    // as "nothing to do here".
    let r = SlotReport {
        target_justification: SlotState::Filled,
        compound_to_target: SlotState::Unfilled,
        tissue_context: SlotState::Unfilled,
        safety_direction: SlotState::FilledButFailed {
            failure: SlotFailure::DirectionCheckNotPassed,
        },
    };
    let text = r.to_string();
    assert!(text.contains("3 of 4 slots blocked"), "{text}");
    assert!(
        text.contains("compound -> target effect: unfilled"),
        "{text}"
    );
    assert!(
        text.contains("safety direction: failed (direction check did not pass)"),
        "{text}"
    );
    assert_eq!(SlotState::Unfilled.label(), "unfilled");
    assert_eq!(
        SlotState::FilledButFailed {
            failure: SlotFailure::ProhibitiveRisk
        }
        .label(),
        "failed"
    );
}
