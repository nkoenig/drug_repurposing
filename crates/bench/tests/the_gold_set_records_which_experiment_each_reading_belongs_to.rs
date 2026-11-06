//! `D-048`: how much of the gold set the experimental-condition axis reaches.
//!
//! `D-045` reported the axis as "four of five scored disagreements". That is a
//! statement about one run's errors and says nothing about how often the axis
//! is live in the set as a whole, so it could not be built on. These figures
//! are computed from the hand-read labels, offline and deterministically, and
//! pinned here for the same reason `bench/extract/effect_size_gold.yaml`'s
//! counts are: a target that can drift to meet an extractor measures nothing.

use dr_bench::extract_gold::GoldSet;

fn gold() -> GoldSet {
    GoldSet::from_yaml_file(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../bench/extract/effect_size_gold.yaml"),
    )
    .expect("gold set must parse")
}

/// The figure that justifies the type.
///
/// Three of the four alternates in the gold set carry the **same measurand**
/// as their row under a different condition. Neither `Measurand` nor
/// `MeasuredEffect::context` separates those readings — both are a protein, or
/// both a transcript, in the same system — so before `D-048` the pipeline had
/// no way to say which of two true numbers a Slot 2 fill was.
#[test]
fn most_alternate_readings_are_separated_only_by_their_condition() {
    let c = gold().condition_coverage();

    assert_eq!(c.rows_with_condition, 5);
    assert_eq!(c.rows_with_alternates, 4);
    assert_eq!(c.alternates_total, 4);
    assert_eq!(c.alternates_only_condition_differs, 3);

    assert!(
        c.alternates_only_condition_differs * 2 > c.alternates_total,
        "if most alternates stop being condition-only, re-read `D-048`'s premise"
    );
}

/// A row recording a condition is not the same population as a row with an
/// alternate, and the difference is the point.
///
/// One row states the experiment its number came from without the article
/// reporting a second one. So "the article is ambiguous" and "the reading
/// names its conditions" are different claims, and a single counter would
/// conflate them — `D-019`'s population error, which this repository has now
/// made six times.
#[test]
fn naming_a_condition_and_having_a_rival_reading_are_different_populations() {
    let set = gold();
    let c = set.condition_coverage();
    assert_ne!(c.rows_with_condition, c.rows_with_alternates);

    let named_but_unrivalled = set
        .rows
        .iter()
        .filter(|r| r.condition.is_some() && r.alternates.is_empty())
        .count();
    assert_eq!(named_but_unrivalled, 1);
}

/// Every alternate names the condition that separates it, or it is not usable
/// as a third outcome at all.
#[test]
fn every_alternate_states_the_condition_that_separates_it() {
    for row in &gold().rows {
        for alt in &row.alternates {
            assert!(
                !alt.condition.trim().is_empty(),
                "row {} has an alternate with no condition, so nothing distinguishes it",
                row.n
            );
            assert!(!alt.measurand.trim().is_empty(), "row {}", row.n);
        }
        if !row.alternates.is_empty() {
            assert!(
                row.condition.is_some(),
                "row {} has alternates but does not say which condition it is itself about",
                row.n
            );
        }
    }
}
