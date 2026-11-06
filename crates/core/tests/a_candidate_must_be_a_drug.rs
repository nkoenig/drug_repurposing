//! `OQ-15` / `D-036`: a candidate must resolve to an approved drug.
//!
//! `D-034` found three candidates emitted against a project premise of
//! **already-approved drugs**: `BRD-A32241587`, `PD-0325901` and
//! `BRD-K36651625`. The first and third are Broad screening-library
//! identifiers naming no marketed substance; the second is a MEK inhibitor
//! tool compound. Nothing checked, because `Candidate.compound` was a bare
//! `String` and the only predicate named `is_approved` lived in Engine P,
//! where it weighted a confidence score and gated nothing.
//!
//! Runs offline. Every value here is a real one read out of the live OpenFDA
//! cache, named in the assertion that uses it, so the file doubles as the
//! inventory of what the gate was built against.

use dr_core::candidate::{BuildError, CandidateBuilder, RiskTier, SafetyVerdict, Slot};
use dr_core::compound::{ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus};
use dr_core::evidence::{
    ClaimType, Confidence, Evidence, ExperimentalCondition, Levels, Measurand, MeasuredEffect,
};
use dr_core::gene::known;
use dr_core::ids::{EvidenceId, Pmid};
use dr_core::provenance::Provenance;

fn ev(id: &str, claim: &str) -> Evidence {
    Evidence {
        id: EvidenceId::new(id).unwrap(),
        claim: ClaimType::Other("test".into()),
        subject: "s".into(),
        object: "o".into(),
        statement: claim.into(),
        provenance: Provenance::primary(Pmid::new(36058289).unwrap(), None),
        confidence: Confidence::new(0.8).unwrap(),
    }
}

fn effect() -> MeasuredEffect {
    MeasuredEffect::new(
        "Allopurinol",
        known::cdkl2().unwrap(),
        1.34,
        Measurand::Transcript,
        "NGN2 glutamatergic neurons",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        Provenance::primary(Pmid::new(38326557).unwrap(), Some("Rarebase".into())),
    )
    .unwrap()
}

fn safe() -> SafetyVerdict {
    SafetyVerdict {
        risk: RiskTier::Low,
        flags: vec![],
        direction_check_passed: true,
        supporting: vec![ev("ev-s", "label read, no seizure hazard")],
    }
}

/// All four slots filled and the safety check passed — the only thing left to
/// decide is whether the compound is a drug.
fn four_full_slots(compound: CompoundRef) -> CandidateBuilder {
    CandidateBuilder::new(compound, known::cdkl2().unwrap())
        .target_justification(ev("ev-1", "CDKL2 phosphorylates a CDKL5 substrate"))
        .compound_to_target(effect())
        .tissue_context(ev("ev-2", "NGN2 neurons"))
        .safety(safe())
}

fn approved(name: &str, app: &str, unii: &str) -> CompoundRef {
    CompoundRef::new(
        name,
        RegulatoryStatus::Approved {
            pathway: ApprovalPathway::from_application_number(app).expect("a real approval"),
            application_number: app.into(),
            accession: CompoundAccession::unii(unii).unwrap(),
        },
    )
}

#[test]
fn the_three_compounds_that_were_actually_emitted_are_all_rejected() {
    // The exact strings from the `D-032` run. None of them resolves to an SPL
    // label, so none has an accession, so none can be emitted.
    for id in ["BRD-A32241587", "PD-0325901", "BRD-K36651625"] {
        let err = four_full_slots(CompoundRef::unresolved(id))
            .build()
            .unwrap_err();
        let BuildError::NotApproved { reason } = err else {
            panic!("{id} must be rejected as not-a-drug, got {err:?}");
        };
        assert!(
            reason.contains(id),
            "the rejection must name what was searched: {reason}"
        );
    }
}

#[test]
fn both_anchors_survive_the_gate() {
    // The whole point of the project. If this fails, the gate is wrong, not
    // the anchors. Values from the live cache: allopurinol ANDA075798 / UNII
    // 63CZ7GJN5I, metformin NDA208026 / UNII 786Z46389E.
    for (name, app, unii, pathway) in [
        (
            "Allopurinol",
            "ANDA075798",
            "63CZ7GJN5I",
            ApprovalPathway::AbbreviatedNewDrug,
        ),
        (
            "Metformin",
            "NDA208026",
            "786Z46389E",
            ApprovalPathway::NewDrug,
        ),
    ] {
        let c = approved(name, app, unii);
        assert!(c.is_approved(), "{name} is approved");
        assert_eq!(
            c.status().accession().map(|a| a.to_string()).unwrap(),
            format!("UNII:{unii}")
        );
        let RegulatoryStatus::Approved {
            pathway: got,
            application_number,
            ..
        } = c.status()
        else {
            panic!("{name} must be Approved");
        };
        assert_eq!(got, &pathway);
        assert_eq!(application_number, app);
        let built = four_full_slots(c).build();
        assert!(built.is_ok(), "{name} must still emit: {built:?}");
        assert_eq!(built.unwrap().compound().name(), name);
    }
}

#[test]
fn a_homeopathic_product_with_a_real_label_is_rejected() {
    // 429 of the 1,705 cached SPL responses carry no application number, and
    // they are overwhelmingly homeopathic. They have genuine labels, so they
    // pass a hazard scan exactly as allopurinol does — Slot 4 cannot tell them
    // apart and was never meant to. Only this gate does.
    let c = CompoundRef::new(
        "CINNAMIC ACID, PHLORIDZINUM, ARGENTUM",
        RegulatoryStatus::MarketedWithoutApproval {
            accession: CompoundAccession::unii("U14A832J8D").unwrap(),
        },
    );
    // It resolved — it has an accession — and still may not be emitted. The
    // two questions are independent.
    assert!(c.accession().is_some());
    assert!(!c.is_approved());
    let BuildError::NotApproved { reason } = four_full_slots(c).build().unwrap_err() else {
        panic!("a marketed-but-unapproved product must be rejected");
    };
    assert!(reason.contains("no application number"), "{reason}");
}

#[test]
fn an_otc_monograph_drug_is_rejected_for_its_own_stated_reason() {
    // `M003` hydrogen peroxide, and the 23 labels citing `505G(a)(3)`. These
    // are lawfully marketed and are real drugs; they are not *approved*, and
    // `OQ-15` admits approved only. The reason must say monograph rather than
    // "no approval", because conflating the two is the error this whole class
    // of fix is about.
    for (name, reference, unii) in [
        ("HYDROGEN PEROXIDE", "M003", "BBX060AN9V"),
        ("MINOXIDIL,BIOTIN", "505G(a)(3)", "5965120SH1"),
    ] {
        let c = CompoundRef::new(
            name,
            RegulatoryStatus::MarketedUnderMonograph {
                reference: reference.into(),
                accession: CompoundAccession::unii(unii).unwrap(),
            },
        );
        let BuildError::NotApproved { reason } = four_full_slots(c).build().unwrap_err() else {
            panic!("{name} must be rejected");
        };
        assert!(reason.contains(reference), "{reason}");
        assert!(
            reason.contains("proposed_screens"),
            "the rejection must say where it goes instead: {reason}"
        );
    }
}

#[test]
fn the_evidence_gates_are_reported_before_the_paperwork_gate() {
    // Ordering is a correctness property, not cosmetics. "We had no effect
    // size" is a statement about the evidence and must not be hidden behind
    // "this is not an approved drug" — `D-031` was caused by exactly that kind
    // of collapsed reporting, and `D-035` is the same shape again.
    let brd = CompoundRef::unresolved("BRD-A32241587");

    // Missing slot wins over approval.
    let missing = CandidateBuilder::new(brd.clone(), known::cdkl2().unwrap())
        .target_justification(ev("ev-1", "paralog"))
        .tissue_context(ev("ev-2", "neurons"))
        .safety(safe())
        .build()
        .unwrap_err();
    assert_eq!(
        missing,
        BuildError::Missing(dr_core::candidate::MissingSlots(vec![
            Slot::CompoundToTarget
        ]))
    );

    // A failed direction check also wins over approval: it is a finding about
    // the biology.
    let failed_dir = four_full_slots(brd.clone())
        .safety(SafetyVerdict {
            direction_check_passed: false,
            ..safe()
        })
        .build()
        .unwrap_err();
    assert_eq!(failed_dir, BuildError::DirectionCheckFailed);

    // And prohibitive risk wins too.
    let prohibitive = four_full_slots(brd)
        .safety(SafetyVerdict {
            risk: RiskTier::Prohibitive,
            ..safe()
        })
        .build()
        .unwrap_err();
    assert_eq!(prohibitive, BuildError::ProhibitiveRisk);
}

#[test]
fn an_unapproved_compound_is_not_a_missing_slot() {
    // The slot report feeds the abstention breakdown. An unapproved compound
    // with complete evidence must not show up there as a blocked slot, or the
    // report would claim the evidence was short when it was not. This is why
    // `D-037` counts it as its own population rather than as a slot.
    let builder = four_full_slots(CompoundRef::unresolved("BRD-A32241587"));
    assert!(
        builder.slot_report().all_filled(),
        "all four slots are filled; the compound is the problem"
    );
    assert!(matches!(
        builder.build(),
        Err(BuildError::NotApproved { .. })
    ));
}

#[test]
fn there_is_no_way_to_call_a_bare_name_approved() {
    // The structural half. `CompoundRef::unresolved` is the only constructor
    // that takes a name alone, and it yields a status that cannot be emitted.
    // Building an approved status requires an accession, and `CompoundAccession`
    // validates. So "approved" cannot be asserted about a string.
    assert!(!CompoundRef::unresolved("Allopurinol").is_approved());
    assert!(CompoundAccession::unii("ALLOPURINOL").is_err());
    assert!(CompoundAccession::rxcui("allopurinol").is_err());
    assert!(CompoundAccession::chembl("allopurinol").is_err());
}
