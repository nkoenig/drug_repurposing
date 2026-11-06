//! `D-048`: a magnitude is ambiguous until it says which experiment produced it.
//!
//! `MeasuredEffect::context` already named the *system* and `Measurand` already
//! named *what* was measured. Neither separates two readings of the same pair
//! taken under different conditions — one dose against another, total protein
//! against phosphorylated protein — and `D-045` measured the consequence: four
//! of its five scored disagreements were a correct reading of a different
//! experiment, which is why that route's precision reads 64.3% against the
//! hand-read row and 92.9% as a true reading of the article.
//!
//! These tests fix two things: that a Slot 2 fill carries the experiment, and
//! that an *absent* condition is reported rather than gated — see
//! [`the_anchors_do_not_record_their_conditions_and_still_fill_slot_two`] for
//! why that is a measurement and not a preference.

use dr_core::evidence::{Direction, ExperimentalCondition, Levels, Measurand};
use dr_core::gene::known;
use dr_layer2::extract::{ExtractionOutcome, Slot2Refusal, VerifiedReading, verify};
use dr_sources::anthropic::{MagnitudeKind, ProposedDirection, ProposedMeasurand, RawProposal};
use dr_sources::bioc::{BiocDocument, parse_biocjson};
use serde_json::json;

/// The passage PMID 37545508 reports twice: one dose, one duration, one cell
/// line, and two molecular forms of the same protein. Both readings are true.
const NKCC1: &str = "In GL26 glioma cells treated with TMZ for 48 h, we observed a 2.4-fold increase in phosphorylated NKCC1 (p-NKCC1), while total NKCC1 (t-NKCC1) rose 1.3-fold over the same interval.";

fn article(section_type: &str, text: &str) -> BiocDocument {
    let body = json!({
        "PubTator3": [{
            "pmid": 37545508,
            "pmcid": "PMC10400000",
            "passages": [{
                "infons": { "section_type": section_type, "type": "paragraph" },
                "offset": 0,
                "text": text,
                "annotations": []
            }]
        }]
    })
    .to_string();
    parse_biocjson(&body).expect("fixture must parse").remove(0)
}

/// A proposal the model could return for `NKCC1`, parameterised on the two
/// axes this file is about. Built through [`verify`] rather than as a
/// `VerifiedReading` literal wherever possible: `D-038`'s lesson is that a
/// struct-literal fixture cannot disagree with the code that builds the real
/// thing.
fn proposal(
    quote: &str,
    measurand: ProposedMeasurand,
    system: &str,
    condition: &str,
) -> RawProposal {
    RawProposal {
        supports_effect_size: true,
        agent: "TMZ".into(),
        agent_is_a_compound: true,
        measured_entity: "NKCC1".into(),
        measured_entity_is_the_gene_product: true,
        magnitude: Some(2.4),
        magnitude_kind: MagnitudeKind::Fold,
        direction: ProposedDirection::Increase,
        measurand,
        system: system.into(),
        condition: condition.into(),
        quote: quote.into(),
        rejection_reason: String::new(),
    }
}

fn verified(p: &RawProposal, doc: &BiocDocument) -> VerifiedReading {
    match verify(p, doc, "TMZ", "NKCC1") {
        ExtractionOutcome::Verified(r) => *r,
        other => panic!("expected a verified reading, got {other:?}"),
    }
}

#[test]
fn a_slot_two_fill_names_the_system_and_the_experiment_separately() {
    let doc = article("RESULTS", NKCC1);
    let p = proposal(
        "a 2.4-fold increase in phosphorylated NKCC1 (p-NKCC1)",
        ProposedMeasurand::Protein,
        "GL26 glioma cells",
        "TMZ 48 h, phosphorylated NKCC1 (p-NKCC1)",
    );
    let reading = verified(&p, &doc);

    assert_eq!(reading.system, "GL26 glioma cells");
    assert_eq!(
        reading.condition.description(),
        Some("TMZ 48 h, phosphorylated NKCC1 (p-NKCC1)")
    );

    let eff = reading
        .to_measured_effect("Temozolomide", known::cdkl2().unwrap(), Direction::Up)
        .expect("an eligible measurand with a stated condition fills Slot 2");

    // The two axes land in two fields and neither is the other.
    assert_eq!(eff.context(), "GL26 glioma cells");
    assert_eq!(
        eff.condition().description(),
        Some("TMZ 48 h, phosphorylated NKCC1 (p-NKCC1)")
    );
    // Extraction cannot say how much there was, and does not pretend to.
    assert_eq!(eff.levels(), &Levels::NotAvailable);
}

/// The reading `Measurand` and `context` cannot tell apart.
///
/// Same compound, same gene, same cell line, same dose, same duration, same
/// measurand — protein in both cases. Only the condition separates 2.4x from
/// 1.3x, which is the whole argument for the field.
#[test]
fn two_readings_a_measurand_cannot_separate_are_separated_by_their_condition() {
    let doc = article("RESULTS", NKCC1);
    let phospho = verified(
        &proposal(
            "a 2.4-fold increase in phosphorylated NKCC1 (p-NKCC1)",
            ProposedMeasurand::Protein,
            "GL26 glioma cells",
            "TMZ 48 h, phosphorylated NKCC1 (p-NKCC1)",
        ),
        &doc,
    );
    let mut total_p = proposal(
        "total NKCC1 (t-NKCC1) rose 1.3-fold",
        ProposedMeasurand::Protein,
        "GL26 glioma cells",
        "TMZ 48 h, total NKCC1 (t-NKCC1)",
    );
    total_p.magnitude = Some(1.3);
    let total = verified(&total_p, &doc);

    assert_eq!(phospho.measurand, total.measurand);
    assert_eq!(phospho.system, total.system);
    assert_ne!(phospho.fold_change, total.fold_change);
    assert_ne!(phospho.condition, total.condition);

    let a = phospho
        .to_measured_effect("Temozolomide", known::cdkl2().unwrap(), Direction::Up)
        .unwrap();
    let b = total
        .to_measured_effect("Temozolomide", known::cdkl2().unwrap(), Direction::Up)
        .unwrap();
    assert_eq!(a.context(), b.context());
    assert_eq!(a.measurand(), b.measurand());
    assert_ne!(a.condition(), b.condition());
}

/// A reading that opposes the route is evidence, and it is evidence *against*.
///
/// Engine L's curated branch signs its magnitude to the direction being
/// scored. Doing that to an extracted reading would turn a measured decrease
/// into a fabricated increase — `D-033`'s shape, a number reaching a field
/// that means something else — so the conversion refuses instead.
#[test]
fn a_reading_that_opposes_the_route_is_refused_rather_than_resigned() {
    let doc = article("RESULTS", NKCC1);
    let mut p = proposal(
        "a 2.4-fold increase in phosphorylated NKCC1 (p-NKCC1)",
        ProposedMeasurand::Protein,
        "GL26 glioma cells",
        "TMZ 48 h",
    );
    p.direction = ProposedDirection::Decrease;
    let reading = verified(&p, &doc);
    assert_eq!(reading.direction, Direction::Down);
    assert!(reading.log2_fold_change() < 0.0);

    let refusal = reading
        .to_measured_effect("Temozolomide", known::cdkl2().unwrap(), Direction::Up)
        .expect_err("a decrease must not fill an upregulation route's Slot 2");
    assert_eq!(
        refusal,
        Slot2Refusal::DirectionOpposesTheRoute {
            reading: Direction::Down,
            route: Direction::Up,
        }
    );

    // And it is a fill for the route it actually supports.
    let eff = reading
        .to_measured_effect("Temozolomide", known::cdkl2().unwrap(), Direction::Down)
        .expect("the same reading fills a downregulation route");
    assert!(eff.log2_fold_change() < 0.0);
}

#[test]
fn a_promoter_reporter_is_a_real_reading_that_does_not_fill_slot_two() {
    let doc = article("RESULTS", NKCC1);
    for m in [
        ProposedMeasurand::PromoterReporter,
        ProposedMeasurand::Unspecified,
    ] {
        let reading = verified(
            &proposal(
                "a 2.4-fold increase in phosphorylated NKCC1 (p-NKCC1)",
                m.clone(),
                "GL26 glioma cells",
                "TMZ 48 h",
            ),
            &doc,
        );
        let refusal = reading
            .to_measured_effect("Temozolomide", known::cdkl2().unwrap(), Direction::Up)
            .expect_err("neither measurand answers what Slot 2 asks");
        assert!(matches!(
            refusal,
            Slot2Refusal::MeasurandCannotFillSlot2 { .. }
        ));
    }
}

/// A magnitude with nowhere to put it is not a usable effect size.
///
/// `MeasuredEffect` requires a context, and "measured somewhere" is the
/// failure that field exists to prevent. A section label is not a system, so
/// there is nothing honest to substitute and the reading is refused.
#[test]
fn a_passage_that_never_says_where_it_measured_is_refused_at_verification() {
    let doc = article("RESULTS", NKCC1);
    let p = proposal(
        "a 2.4-fold increase in phosphorylated NKCC1 (p-NKCC1)",
        ProposedMeasurand::Protein,
        "   ",
        "TMZ 48 h",
    );
    match verify(&p, &doc, "TMZ", "NKCC1") {
        ExtractionOutcome::Rejected { rejection } => {
            assert_eq!(rejection, dr_layer2::extract::Rejection::SystemNotStated);
            // The model's own answer, not a check against the article: a
            // reader auditing a precision figure has to know which is which.
            assert!(!rejection.checked_against_the_article());
        }
        other => panic!("expected a rejection, got {other:?}"),
    }
}

/// An empty condition cannot read as a stated one.
///
/// `D-038` is the precedent: a field that was always empty was
/// indistinguishable from a field that had been read, and nothing failed.
#[test]
fn a_blank_condition_is_unstated_rather_than_an_empty_description() {
    for blank in ["", "   ", "\t\n"] {
        assert_eq!(
            ExperimentalCondition::stated(blank),
            ExperimentalCondition::Unstated
        );
    }
    assert_eq!(
        ExperimentalCondition::stated("  1 nM, 24 h  ").description(),
        Some("1 nM, 24 h")
    );
    assert!(!ExperimentalCondition::Unstated.is_stated());
    assert_eq!(ExperimentalCondition::Unstated.description(), None);
}

/// Why `Unstated` is reported and not gated, as a measurement rather than a
/// preference.
///
/// Both anchors' Slot 2 comes from `CURATED_LITERATURE_MEASUREMENTS` and the
/// Rarebase screen. The two literature rows were entered *without* their
/// conditions and the papers are not in this repository, so a dose written
/// there now would be invented. Gating Slot 2 on a stated condition would
/// therefore withdraw the ADSS1 anchor's emission for want of a field nobody
/// had re-read — not for want of evidence. One emission, not both: the screen
/// row has always stated its dose and timepoint (`D-057`). `D-044`'s
/// `EvidenceCeiling` is the precedent: it labels and does not gate.
///
/// This test is also the reminder that the gap is real and worth closing.
#[test]
fn the_anchors_do_not_record_their_conditions_and_still_fill_slot_two() {
    use dr_layer2::literature::CURATED_LITERATURE_MEASUREMENTS;

    assert_eq!(CURATED_LITERATURE_MEASUREMENTS.len(), 2);
    for c in CURATED_LITERATURE_MEASUREMENTS {
        assert!(
            ExperimentalCondition::stated(c.condition) == ExperimentalCondition::Unstated,
            "PMID {} now records a condition; update this test and `D-048`'s note",
            c.pmid
        );
        // The measurand is recorded, which is what `D-043` bought, and it is
        // the thing that does gate.
        assert!(c.measurand.can_fill_slot2());
        assert_eq!(c.measurand, Measurand::TranscriptAndProtein);
    }
}

/// A reading with no condition still fills Slot 2, and says so.
#[test]
fn an_unstated_condition_fills_slot_two_and_prints_as_unstated() {
    let doc = article("RESULTS", NKCC1);
    let reading = verified(
        &proposal(
            "a 2.4-fold increase in phosphorylated NKCC1 (p-NKCC1)",
            ProposedMeasurand::Protein,
            "GL26 glioma cells",
            "",
        ),
        &doc,
    );
    assert_eq!(reading.condition, ExperimentalCondition::Unstated);

    let eff = reading
        .to_measured_effect("Temozolomide", known::cdkl2().unwrap(), Direction::Up)
        .expect("an absent condition is reported, not gated");
    assert_eq!(eff.condition().description(), None);
    assert_eq!(eff.condition().to_string(), "condition not stated");
}

/// The provenance locus points at the passage the quote was found in, so a
/// reader can go back to it.
#[test]
fn an_extracted_fill_cites_where_in_the_article_the_quote_sits() {
    let doc = article("RESULTS", NKCC1);
    let reading = verified(
        &proposal(
            "a 2.4-fold increase in phosphorylated NKCC1 (p-NKCC1)",
            ProposedMeasurand::Protein,
            "GL26 glioma cells",
            "TMZ 48 h",
        ),
        &doc,
    );
    let eff = reading
        .to_measured_effect("Temozolomide", known::cdkl2().unwrap(), Direction::Up)
        .unwrap();
    let citation = eff.provenance().citation();
    assert!(citation.contains("37545508"), "{citation}");
    assert!(citation.contains("results"), "{citation}");
    assert!(citation.contains("offset"), "{citation}");
}

/// The condition cannot change any verdict, which is what "reported, never
/// gated" has to mean to be worth saying.
///
/// Audited at the time of writing: all six non-test readers of `condition()`
/// are a report line, a CSV cell, or the accessor itself. This asserts the
/// property rather than the audit, because an audit goes stale and `D-039` is
/// the precedent — a new kind of entry was added to a list and the readers
/// that indexed into it were not re-checked.
#[test]
fn the_condition_changes_nothing_a_gate_decides() {
    let doc = article("RESULTS", NKCC1);
    let with = verified(
        &proposal(
            "a 2.4-fold increase in phosphorylated NKCC1 (p-NKCC1)",
            ProposedMeasurand::Protein,
            "GL26 glioma cells",
            "TMZ 48 h, phosphorylated NKCC1 (p-NKCC1)",
        ),
        &doc,
    );
    let without = verified(
        &proposal(
            "a 2.4-fold increase in phosphorylated NKCC1 (p-NKCC1)",
            ProposedMeasurand::Protein,
            "GL26 glioma cells",
            "",
        ),
        &doc,
    );
    assert!(with.condition.is_stated());
    assert!(!without.condition.is_stated());

    let a = with
        .to_measured_effect("Temozolomide", known::cdkl2().unwrap(), Direction::Up)
        .unwrap();
    let b = without
        .to_measured_effect("Temozolomide", known::cdkl2().unwrap(), Direction::Up)
        .unwrap();

    // Everything a slot or a score reads is identical.
    assert_eq!(a.can_fill_slot2(), b.can_fill_slot2());
    assert!(a.can_fill_slot2());
    assert_eq!(a.log2_fold_change(), b.log2_fold_change());
    assert_eq!(a.fold_change(), b.fold_change());
    assert_eq!(a.direction(), b.direction());
    assert_eq!(a.measurand(), b.measurand());
    assert_eq!(a.context(), b.context());
    assert_eq!(a.levels(), b.levels());
    assert_eq!(a.provenance().tier(), b.provenance().tier());
}
