//! `D-048`: Engine L's Slot 2 had exactly one source, and it was a hard-coded table.
//!
//! `crates/layer2/src/literature.rs` produced a `MeasuredEffect` only from
//! `CURATED_LITERATURE_MEASUREMENTS` — two ADSS2 papers whose magnitudes were
//! typed into the binary by hand, and which `D-057` could not source. Every other retrieved paper took a branch returning
//! `None`, which is the `1,194 of 1,242` Slot 2 failures `OQ-13` records. The
//! `D-045` extraction route existed, was scored, and was consumed by nothing
//! but its own bench scorer.
//!
//! These tests cover the join: an extracted reading can fill Slot 2, a curated
//! measurement still wins where both exist, and the route is off unless a
//! caller asks — which is what keeps every existing benchmark figure valid.

use dr_core::evidence::{CuratedEvidence, Direction, ExperimentalCondition, Measurand};
use dr_core::gene::known;
use dr_core::ids::Pmid;
use dr_layer2::extract::VerifiedReading;
use dr_layer2::literature::evaluate_literature_relations;
use dr_sources::bioc::{QuoteLocation, Section};
use dr_sources::pubtator::{Relation, RelationType, SearchHit};

/// A paper PubTator links for the pair, carrying no magnitude in its snippet —
/// which is the normal case and the reason extraction exists.
fn hit(pmid: u32) -> SearchHit {
    SearchHit {
        pmid: Pmid::new(pmid).unwrap(),
        title: "Metformin and purine nucleotide cycle flux.".into(),
        journal: "Eur J Pharmacol".into(),
        authors: vec!["Cheng X".into()],
        date: Some("2022-11-05".into()),
        doi: None,
        pmcid: Some("PMC9000000".into()),
        text_hl: "@<m>CHEMICAL_Metformin</m> regulated the expression of @<m>GENE_ADSS</m>.".into(),
    }
}

fn relation() -> Relation {
    Relation {
        relation: RelationType::PositiveCorrelate,
        source: "@CHEMICAL_Metformin".into(),
        target: "@GENE_ADSS".into(),
        publications: 1,
    }
}

fn reading(pmid: u32, fold: f64, measurand: Measurand) -> VerifiedReading {
    VerifiedReading {
        pmid,
        location: QuoteLocation {
            section: Section::Results,
            passage_index: 0,
            offset_in_passage: 12,
        },
        quote: "metformin increased ADSS2 protein 1.8-fold".into(),
        agent: "Metformin".into(),
        measured_entity: "ADSS2 protein".into(),
        fold_change: fold,
        direction: Direction::Up,
        measurand,
        system: "C2C12 myotubes".into(),
        condition: ExperimentalCondition::stated("2 mM metformin, 24 h"),
        text: dr_sources::bioc::TextOrigin::PubTator,
    }
}

/// The join, end to end through the engine's own evaluator.
#[test]
fn an_extracted_reading_fills_slot_two_for_a_paper_with_no_curated_entry() {
    let adss2 = known::adss2().unwrap();
    // PMID 36058289 is curated; use a different paper so this exercises the
    // extracted branch rather than the table.
    let out = evaluate_literature_relations(
        &adss2,
        Direction::Up,
        vec![("ADSS".into(), relation(), vec![hit(40000001)])],
        CuratedEvidence::Admitted,
        &[(
            "Metformin".into(),
            reading(40000001, 1.8, Measurand::Protein),
        )],
    );

    let h = out
        .iter()
        .find(|h| h.compound == "Metformin")
        .expect("the compound is still a hit");
    let eff = h
        .measured_effect
        .as_ref()
        .expect("the extracted reading fills Slot 2");
    assert_eq!(eff.measurand(), &Measurand::Protein);
    assert_eq!(eff.context(), "C2C12 myotubes");
    assert_eq!(eff.condition().description(), Some("2 mM metformin, 24 h"));
    assert!(h.isoform_note.contains("extracted and verified"));
}

/// Nothing changes for a run that does not ask for extraction.
///
/// This is the test that keeps every benchmark figure in the repository valid:
/// with no readings passed in, Engine L behaves exactly as it did before
/// `D-048`, and Slot 2 stays unfilled for a paper with no curated entry.
#[test]
fn with_no_readings_slot_two_is_unfilled_exactly_as_before() {
    let adss2 = known::adss2().unwrap();
    let out = evaluate_literature_relations(
        &adss2,
        Direction::Up,
        vec![("ADSS".into(), relation(), vec![hit(40000001)])],
        CuratedEvidence::Admitted,
        &[],
    );
    let h = out.iter().find(|h| h.compound == "Metformin").unwrap();
    assert!(h.measured_effect.is_none());
}

/// A hand-read measurement outranks an extracted one for the same paper.
///
/// A human read that paper; the model read a passage of it. Where both speak
/// to the same pair the curated branch wins, which is why `--no-curated` is
/// still the arm that tests the method (`D-044`).
#[test]
fn a_curated_measurement_outranks_an_extracted_one() {
    let adss2 = known::adss2().unwrap();
    let out = evaluate_literature_relations(
        &adss2,
        Direction::Up,
        vec![("ADSS".into(), relation(), vec![hit(36058289)])],
        CuratedEvidence::Admitted,
        &[(
            "Metformin".into(),
            reading(36058289, 9.9, Measurand::Protein),
        )],
    );
    let eff = out[0].measured_effect.as_ref().unwrap();
    // The curated log2 is 0.85; the extracted fixture's is log2(9.9).
    assert!((eff.log2_fold_change() - 0.85).abs() < 1e-9);
    assert_eq!(eff.measurand(), &Measurand::TranscriptAndProtein);
}

/// Several readings of one pair are normal and they are not interchangeable.
///
/// `D-041`: the same compound and gene honestly report 1.8x (mRNA), 1.2x
/// (protein) and 3.5x (promoter reporter). The choice has to be deterministic
/// or the emitted number depends on retrieval order, so the fill prefers the
/// measurand that reaches closest to the product working.
#[test]
fn the_strongest_measurand_wins_among_several_readings_of_one_pair() {
    let adss2 = known::adss2().unwrap();
    let out = evaluate_literature_relations(
        &adss2,
        Direction::Up,
        vec![("ADSS".into(), relation(), vec![hit(40000001)])],
        CuratedEvidence::Admitted,
        &[
            // Deliberately ordered weakest-first: a fill that took the first
            // match would report the transcript reading.
            (
                "Metformin".into(),
                reading(40000001, 1.8, Measurand::Transcript),
            ),
            (
                "Metformin".into(),
                reading(40000001, 1.2, Measurand::Activity),
            ),
            (
                "Metformin".into(),
                reading(40000001, 3.5, Measurand::PromoterReporter),
            ),
        ],
    );
    let eff = out[0].measured_effect.as_ref().unwrap();
    assert_eq!(eff.measurand(), &Measurand::Activity);
}

/// A reading whose only measurand cannot fill Slot 2 leaves it unfilled rather
/// than falling back to a weaker claim.
#[test]
fn a_promoter_reporter_reading_alone_leaves_slot_two_unfilled() {
    let adss2 = known::adss2().unwrap();
    let out = evaluate_literature_relations(
        &adss2,
        Direction::Up,
        vec![("ADSS".into(), relation(), vec![hit(40000001)])],
        CuratedEvidence::Admitted,
        &[(
            "Metformin".into(),
            reading(40000001, 3.5, Measurand::PromoterReporter),
        )],
    );
    assert!(out[0].measured_effect.is_none());
}

/// A reading for a different compound never reaches this compound's Slot 2.
#[test]
fn a_reading_about_another_compound_does_not_fill_this_one() {
    let adss2 = known::adss2().unwrap();
    let out = evaluate_literature_relations(
        &adss2,
        Direction::Up,
        vec![("ADSS".into(), relation(), vec![hit(40000001)])],
        CuratedEvidence::Admitted,
        &[(
            "Imeglimin".into(),
            reading(40000001, 1.8, Measurand::Protein),
        )],
    );
    assert!(out[0].measured_effect.is_none());
}

/// `D-008`'s symbol history reaches the extraction stage too.
///
/// `Relation::other_endpoint` returns `source` whenever `source` is not the
/// handle you queried with. A relation retrieved under the pre-rename symbol
/// `ADSS` has `@GENE_ADSS` on one side; asking it for the partner of
/// `@GENE_ADSS2` — the canonical symbol — hands back the *gene*, not the
/// chemical. Code that then tests for a `@CHEMICAL_` prefix skips the pair and
/// says nothing, which is a false negative that looks like a literature with
/// no compounds in it.
///
/// This asserts the direction that is easy to get wrong: the gene as the
/// relation's `source`, queried under the renamed symbol.
#[test]
fn a_relation_retrieved_under_a_renamed_symbol_still_finds_its_compound() {
    use dr_sources::pubtator::EntityId;

    let gene_first = Relation {
        relation: RelationType::PositiveCorrelate,
        source: "@GENE_ADSS".into(),
        target: "@CHEMICAL_Metformin".into(),
        publications: 1,
    };

    // Queried under the symbol the relation was retrieved with: correct.
    assert_eq!(
        gene_first.other_endpoint(&EntityId::gene("ADSS")),
        "@CHEMICAL_Metformin"
    );
    // Queried under the canonical symbol: hands back the gene, and anything
    // filtering on `@CHEMICAL_` drops the pair.
    assert_eq!(
        gene_first.other_endpoint(&EntityId::gene("ADSS2")),
        "@GENE_ADSS"
    );

    // Engine L's evaluator uses the matched symbol and so still fills Slot 2.
    let adss2 = known::adss2().unwrap();
    let out = evaluate_literature_relations(
        &adss2,
        Direction::Up,
        vec![("ADSS".into(), gene_first, vec![hit(40000001)])],
        CuratedEvidence::Admitted,
        &[(
            "Metformin".into(),
            reading(40000001, 1.8, Measurand::Protein),
        )],
    );
    let h = out
        .iter()
        .find(|h| h.compound == "Metformin")
        .expect("the compound survives the rename");
    assert!(h.measured_effect.is_some());
}
