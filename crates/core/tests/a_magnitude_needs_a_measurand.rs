//! `D-041` — an effect size needs a measurand, and the same compound and gene
//! honestly report several.
//!
//! PMID 22028826 measures nabumetone on utrophin at **1.8-fold (mRNA)**,
//! **1.2-fold (protein)** and **3.5-fold (promoter reporter)**. All three are
//! correct readings of that paper. Across the full-text corpus `D-041` built,
//! **152 of 869** distinct (pmid, chemical, gene) pairs carry more than one
//! magnitude and **62 differ only by measurand**.
//!
//! So a Slot 2 fill without a measurand is not *approximately* right — it is
//! ambiguous between numbers that disagree with each other by threefold, and a
//! report quoting one of them makes a claim the paper does not support. That is
//! the same category of error as `D-033`, where a rank statistic stood in for
//! an effect size: a number that sits near the right words is not the quantity
//! the slot asked for.
//!
//! These tests assert three things:
//!
//! 1. the three readings are three different effects, each constructible;
//! 2. a measurand that cannot answer Slot 2 is reported as **that slot's own
//!    failure** and never as an absence — `D-037`'s contract, now applying to a
//!    second slot;
//! 3. a reading about something that is not the gene's product cannot be built
//!    into a `MeasuredEffect` at all, because it is not a compound's effect on
//!    a gene. That is the largest error class in the hand-read gold set, 5 of
//!    40 rows, and the quotes below are three of them verbatim.

use dr_core::BuildError;
use dr_core::candidate::{CandidateBuilder, RiskTier, SafetyVerdict, Slot, SlotFailure, SlotState};
use dr_core::compound::{ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus};
use dr_core::evidence::{
    ClaimType, Confidence, Direction, EffectError, Evidence, ExperimentalCondition, Levels,
    Measurand, MeasuredEffect,
};
use dr_core::gene::{GeneRef, known};
use dr_core::ids::{Accession, EvidenceId, Pmid};
use dr_core::provenance::Provenance;

/// UTRN, NCBI gene 7402 — the accession PubTator annotates in PMID 22028826's
/// own title, and the target Layer 1 ranks first for BM-M001 (Duchenne).
fn utrn() -> GeneRef {
    GeneRef::new(Accession::ncbi_gene(7402).unwrap(), "UTRN")
}

fn nabumetone_paper() -> Provenance {
    Provenance::primary(Pmid::new(22028826).unwrap(), Some("Fig 1".into()))
}

fn nabumetone(fold: f64, measurand: Measurand) -> Result<MeasuredEffect, EffectError> {
    MeasuredEffect::new(
        "Nabumetone",
        utrn(),
        fold.log2(),
        measurand,
        "C2C12 myotubes",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        nabumetone_paper(),
    )
}

// ---------------------------------------------------------------------------
// 1. One compound, one gene, one paper, three right answers.
// ---------------------------------------------------------------------------

#[test]
fn one_paper_reports_three_magnitudes_for_one_compound_and_gene() {
    let mrna = nabumetone(1.8, Measurand::Transcript).unwrap();
    let protein = nabumetone(1.2, Measurand::Protein).unwrap();
    let reporter = nabumetone(3.5, Measurand::PromoterReporter).unwrap();

    // Same agent, same target, same source. Only the measurand differs, and the
    // magnitudes differ by nearly threefold.
    for e in [&mrna, &protein, &reporter] {
        assert_eq!(e.compound(), "Nabumetone");
        assert_eq!(e.target().accession(), utrn().accession());
        assert_eq!(e.direction(), Direction::Up);
    }
    assert!((mrna.fold_change() - 1.8).abs() < 1e-9);
    assert!((protein.fold_change() - 1.2).abs() < 1e-9);
    assert!((reporter.fold_change() - 3.5).abs() < 1e-9);

    assert_ne!(
        mrna, protein,
        "two readings of the same pair are not the same effect; this inequality \
         is what a Slot 2 fill without a measurand threw away"
    );
}

// ---------------------------------------------------------------------------
// 2. A measurand that cannot answer Slot 2 fails that slot; it is not absent.
// ---------------------------------------------------------------------------

fn ev(id: &str) -> Evidence {
    Evidence {
        id: EvidenceId::new(id).unwrap(),
        claim: ClaimType::ParalogOf,
        subject: "UTRN".into(),
        object: "DMD".into(),
        provenance: nabumetone_paper(),
        confidence: Confidence::new(0.8).unwrap(),
        statement: "UTRN is the compensating paralog for DMD".into(),
    }
}

/// Nabumetone as the live pipeline resolves it, read from its real cached SPL
/// label (`.dr-cache/openfda/2026-10-29`): generic name `NABUMETONE`, UNII
/// `LW0TIW155Z`, `ANDA091083`, a single-ingredient label.
fn approved_nabumetone() -> CompoundRef {
    CompoundRef::new(
        "Nabumetone",
        RegulatoryStatus::Approved {
            pathway: ApprovalPathway::AbbreviatedNewDrug,
            application_number: "ANDA091083".into(),
            accession: CompoundAccession::unii("LW0TIW155Z").unwrap(),
        },
    )
}

fn builder_with(effect: MeasuredEffect) -> CandidateBuilder {
    CandidateBuilder::new(approved_nabumetone(), utrn())
        .target_justification(ev("ev-1"))
        .compound_to_target(effect)
        .tissue_context(ev("ev-2"))
        .safety(SafetyVerdict {
            risk: RiskTier::Low,
            flags: vec![],
            direction_check_passed: true,
            supporting: vec![],
        })
}

#[test]
fn an_unspecified_measurand_fails_slot_two_and_is_not_reported_unfilled() {
    let b = builder_with(nabumetone(1.8, Measurand::Unspecified).unwrap());
    let report = b.slot_report();

    assert_eq!(
        report.compound_to_target,
        SlotState::FilledButFailed {
            failure: SlotFailure::MeasurandCannotAnswerSlot2
        }
    );
    // The whole point of `D-037`, applied to a second slot: we *have* the
    // number. Reporting this as "no effect size retrieved" would send the next
    // session looking for a paper that is already in hand.
    assert!(
        report.unfilled().is_empty(),
        "nothing is missing; a magnitude was retrieved and it does not answer the slot"
    );
    assert_eq!(
        report.failed(),
        vec![(
            Slot::CompoundToTarget,
            SlotFailure::MeasurandCannotAnswerSlot2
        )]
    );
    assert!(!report.all_filled());

    match b.build() {
        Err(BuildError::MeasurandCannotAnswerSlot2 { measurand }) => {
            assert_eq!(measurand, "unspecified");
        }
        other => panic!("expected a Slot 2 measurand rejection, got {other:?}"),
    }
}

#[test]
fn a_promoter_reporter_is_a_real_reading_that_does_not_fill_slot_two() {
    // 3.5-fold is the largest of the three numbers in PMID 22028826 and the one
    // a ranker would most like to quote. It measures a construct.
    let reporter = nabumetone(3.5, Measurand::PromoterReporter).unwrap();
    assert!(!reporter.can_fill_slot2());
    assert!(!reporter.measurand().is_abundance());

    assert!(matches!(
        builder_with(reporter).build(),
        Err(BuildError::MeasurandCannotAnswerSlot2 { .. })
    ));
}

#[test]
fn an_abundance_or_activity_measurand_fills_slot_two() {
    for measurand in [
        Measurand::Transcript,
        Measurand::Protein,
        Measurand::TranscriptAndProtein,
        Measurand::Activity,
    ] {
        let e = nabumetone(1.8, measurand.clone()).unwrap();
        assert!(e.can_fill_slot2(), "{measurand} should fill Slot 2");
        let report = builder_with(e).slot_report();
        assert_eq!(
            report.compound_to_target,
            SlotState::Filled,
            "{measurand} should fill Slot 2"
        );
    }
}

/// Pinned so that adding a variant cannot quietly make it Slot-2-eligible, and
/// so that the abundance/activity distinction stays visible. The project's
/// paralog-compensation route asks for abundance; `Activity` is how most
/// approved drugs act on a target, and both answer Slot 2.
#[test]
fn every_measurand_states_whether_it_answers_slot_two() {
    let cases = [
        (Measurand::Transcript, true, true),
        (Measurand::Protein, true, true),
        (Measurand::TranscriptAndProtein, true, true),
        (Measurand::Activity, true, false),
        (Measurand::PromoterReporter, false, false),
        (Measurand::Unspecified, false, false),
        (
            Measurand::NotAGeneProduct("gastrocnemius muscle mass".into()),
            false,
            false,
        ),
    ];
    for (measurand, fills, abundance) in cases {
        assert_eq!(measurand.can_fill_slot2(), fills, "{measurand}");
        assert_eq!(measurand.is_abundance(), abundance, "{measurand}");
    }
}

// ---------------------------------------------------------------------------
// 3. A reading about something other than the gene's product is not an effect
//    on the gene, and cannot be built.
// ---------------------------------------------------------------------------

/// The three quotes are verbatim from `bench/extract/effect_size_gold.yaml`,
/// rows 9, 29 and 33 of the hand-read 40 — the `measurand_is_not_a_gene_product`
/// class. In each one a deterministic extractor found a number, a chemical and
/// a gene in one sentence and the number was about none of them.
#[test]
fn a_number_about_something_other_than_the_gene_product_cannot_be_an_effect() {
    let not_gene_products = [
        // "resulted in an ~ 7% increase in gastrocnemius muscle mass"
        "gastrocnemius muscle mass",
        // "reduced the number of CD11b+CD45hi cells by 50%"
        "count of CD11b+CD45hi cells",
        // "augments the amplitude of ICaL by about 30%"
        "ICaL current amplitude",
    ];
    for what in not_gene_products {
        let err = nabumetone(1.07, Measurand::NotAGeneProduct(what.into()))
            .expect_err("a non-gene-product reading must not become a MeasuredEffect");
        assert_eq!(
            err,
            EffectError::MeasurandIsNotAGeneProduct(what.to_string()),
            "the error must name what was measured instead, so a report can say so"
        );
    }
}

#[test]
fn the_rejection_names_the_measurand_rather_than_reporting_an_empty_slot() {
    // `D-042`'s habit: a report that cannot source its reason must say so, and
    // one that can must name it. "Slot 2 unfilled" and "Slot 2 measured a
    // promoter reporter" call for different work.
    let err = builder_with(nabumetone(3.5, Measurand::PromoterReporter).unwrap())
        .build()
        .expect_err("a promoter reporter does not satisfy invariant 1");
    assert!(
        err.to_string().contains("promoter reporter"),
        "the rejection must name the measurand, got: {err}"
    );
}

// ---------------------------------------------------------------------------
// 4. The anchors are unaffected, and that is a measurement and not a hope.
// ---------------------------------------------------------------------------

#[test]
fn the_allopurinol_anchor_still_fills_slot_two() {
    // The Rarebase Function NGN2 screen is RNA-seq (`D-010`'s
    // `DirectCellScreenAccession` note), so the anchor's Slot 2 evidence is
    // `Transcript` and this change cannot cost it its emission.
    let allopurinol = MeasuredEffect::new(
        "Allopurinol",
        known::cdkl2().unwrap(),
        2.53_f64.log2(),
        Measurand::Transcript,
        "Human iPSC-derived NGN2 glutamatergic neurons (Rarebase Function screen)",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        Provenance::primary(Pmid::new(38326557).unwrap(), Some("Rarebase".into())),
    )
    .unwrap();

    assert!(allopurinol.can_fill_slot2());
    assert!(allopurinol.measurand().is_abundance());
    assert_eq!(allopurinol.measurand().label(), "mRNA");
}

#[test]
fn the_metformin_anchor_reports_two_measurands_that_agree() {
    // Cheng 2022 (PMID 36058289) measures ADSS2 by qPCR *and* western blot and
    // reports ~1.8-fold for both. `TranscriptAndProtein` is a claim the source
    // makes; it is not this table choosing between them, which would be
    // `Unspecified`.
    let metformin = MeasuredEffect::new(
        "Metformin",
        known::adss2().unwrap(),
        0.85,
        Measurand::TranscriptAndProtein,
        "Rat skeletal muscle in vivo (qPCR + Western blot ABclonal A6516 -> P30520 ADSS2)",
        ExperimentalCondition::Unstated,
        Levels::NotAvailable,
        Provenance::primary(Pmid::new(36058289).unwrap(), Some("Fig 4".into())),
    )
    .unwrap();

    assert!(metformin.can_fill_slot2());
    assert_eq!(metformin.measurand().label(), "mRNA and protein");
    assert_ne!(
        metformin.measurand(),
        &Measurand::Unspecified,
        "a concordance the paper states is not the same as a reading we could not pin"
    );
}
