//! A proposed screen tells a reader what its result has to carry before it can
//! fill Slot 2 (`D-074`). That list is a second statement of
//! `MeasuredEffect::new`'s required arguments, and two statements of one fact
//! drift — so this test fails to compile if an argument is added, and fails to
//! pass if a requirement the list names stops being enforced.

use dr_core::candidate::CandidateBuilder;
use dr_core::compound::{ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus};
use dr_core::evidence::{
    ContextMatch, ExperimentalCondition, LevelUnits, Levels, Measurand, MeasuredEffect,
};
use dr_core::gene::GeneRef;
use dr_core::gene_class::{EvidenceCeiling, GeneClass};
use dr_core::ids::Accession;
use dr_core::provenance::Provenance;
use dr_core::screen::{SLOT2_RESULT_REQUIREMENTS, ScreenReadouts};
use dr_core::{Slot, SlotState};

fn adss2() -> GeneRef {
    GeneRef::new(Accession::NcbiGene(159), "ADSS2")
}

fn provenance() -> Provenance {
    Provenance::primary(dr_core::ids::Pmid::new(36058289).unwrap(), None)
}

fn metformin() -> CompoundRef {
    CompoundRef::new(
        "Metformin",
        RegulatoryStatus::Approved {
            pathway: ApprovalPathway::NewDrug,
            application_number: "NDA208026".into(),
            accession: CompoundAccession::unii("786Z46389E").unwrap(),
        },
    )
}

/// Every argument is named, so adding a required one to `MeasuredEffect::new`
/// stops this file compiling and sends the author to
/// [`SLOT2_RESULT_REQUIREMENTS`].
fn a_screen_result() -> MeasuredEffect {
    MeasuredEffect::new(
        "Metformin",
        adss2(),
        0.848, // magnitude and direction
        Measurand::TranscriptAndProtein,
        "human iPSC-derived skeletal myotubes",
        ExperimentalCondition::Stated {
            description: "10 uM, 24 h, human iPSC-derived skeletal myotubes".into(),
        },
        Levels::Known {
            baseline: 12.4,
            reference: 11.9,
            units: LevelUnits::Tpm,
            source: "same libraries".into(),
            context_match: ContextMatch::Exact,
        },
        provenance(),
    )
    .expect("a screen result that carries every requirement is a valid effect")
}

#[test]
fn a_result_carrying_every_requirement_fills_slot_2() {
    let eff = a_screen_result();
    assert!(eff.can_fill_slot2());
    let cand = CandidateBuilder::new(metformin(), adss2())
        .compound_to_target(eff)
        .slot_report();
    assert_eq!(cand.state(Slot::CompoundToTarget), SlotState::Filled);
}

#[test]
fn each_requirement_the_screen_names_is_one_the_constructor_enforces() {
    // Four requirements, four checks. A list of advice nothing enforces is the
    // shape `D-035` left behind: a statement that reads as a guarantee.
    assert_eq!(SLOT2_RESULT_REQUIREMENTS.len(), 4);

    // 1. A magnitude with a direction. A statistic is not one, and zero has no
    //    direction (`D-033`).
    assert!(
        MeasuredEffect::new(
            "Metformin",
            adss2(),
            0.0,
            Measurand::TranscriptAndProtein,
            "myotubes",
            ExperimentalCondition::Unstated,
            Levels::NotAvailable,
            provenance(),
        )
        .is_err()
    );

    // 2. Levels, and 3. condition: both are required arguments, so there is no
    //    call that omits them. `NotAvailable` and `Unstated` are the honest
    //    states and are reported rather than refused (`D-044`, `D-048`), which
    //    is why the screen asks for them in words.
    let thin = MeasuredEffect::new(
        "Metformin",
        adss2(),
        0.848,
        Measurand::TranscriptAndProtein,
        "myotubes",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        provenance(),
    )
    .expect("a ratio with no baseline is still a reading");
    assert_eq!(thin.levels(), &Levels::NotAvailable);
    assert_eq!(thin.condition(), &ExperimentalCondition::Unstated);

    // 4. What was measured. An unspecified measurand does not fill the slot.
    let unspecified = MeasuredEffect::new(
        "Metformin",
        adss2(),
        0.848,
        Measurand::Unspecified,
        "myotubes",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        provenance(),
    )
    .expect("an unspecified measurand is a reading, not a construction error");
    assert!(!unspecified.can_fill_slot2());
}

#[test]
fn the_abundance_arm_a_screen_proposes_is_a_measurand_that_fills_slot_2() {
    // The screen may only ask for something Slot 2 can take. This is the
    // coupling between what the proposal says and what the contract accepts.
    for class in [
        GeneClass::KinaseOrPhosphatase,
        GeneClass::MetabolicEnzyme,
        GeneClass::TranscriptionFactorOrChromatin,
        GeneClass::StructuralOrScaffold,
        GeneClass::TransporterOrChannel,
        GeneClass::Receptor,
        GeneClass::Unclassified,
    ] {
        let r = ScreenReadouts::for_class(class);
        assert!(
            r.abundance.fills_slot2(),
            "{class}: the abundance arm must be a measurand Slot 2 accepts"
        );
        if let Some(f) = &r.functional {
            assert!(f.fills_slot2(), "{class}: so must the functional arm");
            assert_eq!(f.ceiling(class), EvidenceCeiling::Functional);
        }
    }
}
