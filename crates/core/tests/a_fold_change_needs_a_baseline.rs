//! `D-044` — a ratio is not a quantity, and a measurand is not a readout.
//!
//! Two gaps, both found by reading the Stage 4 blinded run packet against this
//! codebase, and both the same shape as `D-043`: a field that could be absent.
//!
//! 1. `log2_fold_change` says how much the gene moved and never how much there
//!    was. A paralog at 0.001 tripled to 0.003 is a strong relative effect and
//!    a negligible absolute one, and nothing in `MeasuredEffect` could tell
//!    those apart. [`Levels`] is required for the reason [`Measurand`] is.
//!
//! 2. Slot 2 asks by how much a compound changed a gene. It has never asked
//!    whether the thing measured is the thing that has to change. CDKL5 is a
//!    kinase: "working" means substrates get phosphorylated, and no transcript
//!    measurement shows that, however large.
//!
//! The second one labels and does not block. Gating on it would withdraw both
//! anchors on the strength of a keyword rule, and what gating costs has not
//! been measured. These tests pin that it stays a label.

use dr_core::candidate::{CandidateBuilder, RiskTier, SafetyVerdict};
use dr_core::compound::{ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus};
use dr_core::evidence::{
    ClaimType, Confidence, ContextMatch, CuratedEvidence, Evidence, ExperimentalCondition,
    LevelUnits, Levels, Measurand, MeasuredEffect,
};
use dr_core::gene::known;
use dr_core::gene_class::{EvidenceCeiling, GeneClass, TranscriptReach};
use dr_core::ids::{EvidenceId, Pmid};
use dr_core::provenance::Provenance;

fn prov() -> Provenance {
    Provenance::primary(Pmid::new(38326557).unwrap(), Some("Rarebase".into()))
}

/// The CDKL5 anchor exactly as the pipeline now builds it: allopurinol raising
/// CDKL2 2.53-fold on an RNA-seq readout, with CDKL2's and CDKL5's GTEx v8
/// Brain_Cortex medians as baseline and reference.
///
/// The levels are `Transferred` and that is the point: the fold change was
/// measured in iPSC-derived NGN2 neurons and the levels are adult post-mortem
/// bulk cortex. The arithmetic runs either way; the type makes the transfer a
/// stated property instead of an assumption the reader has to reconstruct.
fn anchor_effect() -> MeasuredEffect {
    MeasuredEffect::new(
        "Allopurinol",
        known::cdkl2().unwrap(),
        2.53_f64.log2(),
        Measurand::Transcript,
        "Human iPSC-derived NGN2 glutamatergic neurons (Rarebase Function screen)",
        ExperimentalCondition::Unstated,
        Levels::Known {
            baseline: 3.57879,
            reference: 8.11125,
            units: LevelUnits::Tpm,
            source: "GTEx v8 median TPM, Brain_Cortex (cache 2026-10-24)".into(),
            context_match: ContextMatch::Transferred,
        },
        prov(),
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

#[test]
fn the_same_fold_change_means_opposite_things_at_different_baselines() {
    // The defect in one assertion. Both compounds triple their target; one
    // reaches parity with the reference and the other reaches 0.3% of it.
    // Before `Levels` these two were the same record.
    let strong = MeasuredEffect::new(
        "CompoundA",
        known::cdkl2().unwrap(),
        3.0_f64.log2(),
        Measurand::Transcript,
        "cortex",
        ExperimentalCondition::Unstated,
        Levels::Known {
            baseline: 3.0,
            reference: 9.0,
            units: LevelUnits::Tpm,
            source: "one dataset".into(),
            context_match: ContextMatch::Exact,
        },
        prov(),
    )
    .unwrap();
    let negligible = MeasuredEffect::new(
        "CompoundB",
        known::cdkl2().unwrap(),
        3.0_f64.log2(),
        Measurand::Transcript,
        "cortex",
        ExperimentalCondition::Unstated,
        Levels::Known {
            baseline: 0.001,
            reference: 9.0,
            units: LevelUnits::Tpm,
            source: "one dataset".into(),
            context_match: ContextMatch::Exact,
        },
        prov(),
    )
    .unwrap();

    assert!((strong.log2_fold_change() - negligible.log2_fold_change()).abs() < 1e-12);
    assert!((strong.reference_ratio().unwrap() - 1.0).abs() < 1e-9);
    assert!(negligible.reference_ratio().unwrap() < 0.001);
}

#[test]
fn absent_levels_are_a_state_and_not_a_zero() {
    // The `D-043` argument applied again: `NotAvailable` is constructible and
    // honest, and what is impossible is forgetting to say. A missing baseline
    // must never read as a baseline of zero, which would make every effect
    // look like it started from nothing.
    let e = MeasuredEffect::new(
        "Metformin",
        known::adss2().unwrap(),
        0.85,
        Measurand::TranscriptAndProtein,
        "Rat skeletal muscle in vivo",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        prov(),
    )
    .unwrap();

    assert!(!e.levels().is_known());
    assert_eq!(e.resulting_level(), None);
    assert_eq!(e.reference_ratio(), None);
    // And it is still a perfectly good Slot 2 fill: levels are a richer
    // reading, not a new requirement (`D-044` does not re-open invariant 1).
    assert!(e.can_fill_slot2());
}

#[test]
fn the_anchor_now_carries_the_arithmetic_the_packet_asks_for() {
    let e = anchor_effect();
    // 3.57879 TPM * 2.53 = 9.054, against CDKL5's 8.111 in the same tissue
    // and dataset.
    let resulting = e.resulting_level().unwrap();
    assert!(
        (resulting - 9.054).abs() < 0.01,
        "resulting level was {resulting}"
    );
    let ratio = e.reference_ratio().unwrap();
    assert!(
        (ratio - 1.116).abs() < 0.01,
        "reference ratio was {ratio}; the anchor lands near parity"
    );

    // And the transfer is recorded rather than implied. This is the assertion
    // that stops the number above being quoted as a context-matched result.
    match e.levels() {
        Levels::Known { context_match, .. } => {
            assert_eq!(*context_match, ContextMatch::Transferred)
        }
        Levels::NotAvailable => panic!("the anchor carries levels"),
    }
}

#[test]
fn a_transcript_measurement_on_a_kinase_is_a_proxy_and_still_fills_slot_two() {
    // The sharpest claim in the packet, and the one that lands on our own
    // flagship result. CDKL2 is a kinase; this is an mRNA measurement; so it
    // cannot show that any substrate got phosphorylated.
    let e = anchor_effect();
    assert_eq!(
        e.evidence_ceiling(GeneClass::KinaseOrPhosphatase),
        EvidenceCeiling::ExpressionProxy
    );

    // It labels. It does not block, and nothing downstream treats it as a
    // failure: the slot fills and the candidate builds.
    assert!(e.can_fill_slot2());
    let built = CandidateBuilder::new(allopurinol(), known::cdkl2().unwrap())
        .target_justification(ev("ev-1"))
        .compound_to_target(e)
        .tissue_context(ev("ev-2"))
        .safety(SafetyVerdict {
            risk: RiskTier::Low,
            flags: vec![],
            direction_check_passed: true,
            supporting: vec![],
        })
        .build();
    assert!(
        built.is_ok(),
        "a proxy ceiling is a lower-tier result, not a withheld candidate"
    );
}

#[test]
fn activity_is_functional_and_an_unresolved_class_is_never_quietly_functional() {
    // Allopurinol on XDH is enzyme inhibition: the measurand reads the product
    // doing its job, so the ceiling is functional.
    assert_eq!(
        Measurand::Activity.ceiling_for(GeneClass::MetabolicEnzyme),
        EvidenceCeiling::Functional
    );
    // Abundance is a proxy for every class, because how much product exists is
    // not what any of these classes' functional readout asks.
    for class in [
        GeneClass::TranscriptionFactorOrChromatin,
        GeneClass::KinaseOrPhosphatase,
        GeneClass::MetabolicEnzyme,
        GeneClass::StructuralOrScaffold,
        GeneClass::TransporterOrChannel,
        GeneClass::Receptor,
    ] {
        for m in [
            Measurand::Transcript,
            Measurand::Protein,
            Measurand::TranscriptAndProtein,
            Measurand::PromoterReporter,
        ] {
            assert_eq!(
                m.ceiling_for(class),
                EvidenceCeiling::ExpressionProxy,
                "{m} on a {class}"
            );
        }
    }
    // An unknown class and an unknown measurand both answer `Undetermined`.
    // Neither may collapse into `Functional`: a ceiling nobody could compute
    // must not read as one that came out well.
    assert_eq!(
        Measurand::Transcript.ceiling_for(GeneClass::Unclassified),
        EvidenceCeiling::Undetermined
    );
    assert_eq!(
        Measurand::Unspecified.ceiling_for(GeneClass::KinaseOrPhosphatase),
        EvidenceCeiling::Undetermined
    );
    assert!(!EvidenceCeiling::Undetermined.is_functional());
}

#[test]
fn the_ceiling_says_which_open_question_a_target_belongs_to() {
    // The planning use, and the reason `TranscriptReach` is a separate answer
    // from the ceiling. For a kinase no amount of better literature extraction
    // produces a functional Slot 2 fill, so that target is `OQ-14`'s problem
    // and not `OQ-13`'s. For a transcription factor it is the other way round.
    assert_eq!(
        GeneClass::KinaseOrPhosphatase.transcript_reach(),
        TranscriptReach::DoesNotReach
    );
    assert_eq!(
        GeneClass::TranscriptionFactorOrChromatin.transcript_reach(),
        TranscriptReach::Reaches
    );
    assert_eq!(
        GeneClass::KinaseOrPhosphatase.functional_readout(),
        "substrate phospho-occupancy"
    );
}

#[test]
fn levels_that_are_not_numbers_refuse_construction() {
    // Same treatment as a degenerate fold change: a negative or non-finite
    // level is not a thin reading, it is not a reading.
    for (baseline, reference) in [
        (-1.0, 9.0),
        (3.0, -9.0),
        (f64::NAN, 9.0),
        (3.0, f64::INFINITY),
    ] {
        let r = MeasuredEffect::new(
            "X",
            known::cdkl2().unwrap(),
            1.0,
            Measurand::Transcript,
            "cortex",
            ExperimentalCondition::Unstated,
            Levels::Known {
                baseline,
                reference,
                units: LevelUnits::Tpm,
                source: "s".into(),
                context_match: ContextMatch::Exact,
            },
            prov(),
        );
        assert!(
            r.is_err(),
            "accepted baseline {baseline} reference {reference}"
        );
    }

    // A zero reference is a real reading (the gene is off there) and does not
    // refuse; it yields no ratio, which is different from a ratio of zero.
    let e = MeasuredEffect::new(
        "X",
        known::cdkl2().unwrap(),
        1.0,
        Measurand::Transcript,
        "cortex",
        ExperimentalCondition::Unstated,
        Levels::Known {
            baseline: 3.0,
            reference: 0.0,
            units: LevelUnits::Tpm,
            source: "s".into(),
            context_match: ContextMatch::Exact,
        },
        prov(),
    )
    .unwrap();
    assert_eq!(e.reference_ratio(), None);
    assert!(e.resulting_level().is_some());
}

#[test]
fn a_blinded_run_is_a_different_claim_from_a_normal_one() {
    // `CuratedEvidence` exists so that "the pipeline found allopurinol" and
    // "the pipeline was handed allopurinol and reported it" cannot be written
    // the same way. The default is `Admitted`, because withholding is the
    // deliberate act.
    assert_eq!(CuratedEvidence::default(), CuratedEvidence::Admitted);
    assert!(CuratedEvidence::Admitted.admits_curated());
    assert!(!CuratedEvidence::Withheld.admits_curated());
    assert!(CuratedEvidence::Withheld.to_string().contains("blinded"));
}
