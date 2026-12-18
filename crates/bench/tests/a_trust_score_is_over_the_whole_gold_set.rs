//! `D-081`: a reader's trust score is its precision over the whole gold set,
//! or it is not written at all.

use dr_bench::extract_gold::{GoldSet, score};
use dr_layer2::extract::{ExtractionOutcome, ReadingTrust};
use dr_sources::reader::{Provider, ReaderModel};

fn gold() -> GoldSet {
    GoldSet::from_yaml_file(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../bench/extract/effect_size_gold.yaml"),
    )
    .unwrap()
}

#[test]
fn a_score_with_a_row_not_attempted_is_refused() {
    let set = gold();
    let reader = ReaderModel::new(Provider::Google, "gemini-test");
    let mut outcomes: Vec<_> = set
        .rows
        .iter()
        .map(|r| {
            (
                r.n,
                Ok(ExtractionOutcome::NoEffectSize {
                    reason: "test".into(),
                }),
            )
        })
        .collect();
    outcomes[0].1 = Err("the full text could not be fetched".into());
    let card = score(&set, &outcomes);
    let err = card
        .reading_trust_score(
            &reader,
            dr_layer2::extract::GOLD_SET_SHA256,
            "2026-11-21".parse().unwrap(),
            None,
        )
        .unwrap_err();
    assert!(
        err.contains("1 of 40 gold rows were not attempted"),
        "{err}"
    );
}

#[test]
fn a_reader_that_proposes_nothing_is_measured_and_does_not_clear_the_bar() {
    let set = gold();
    let reader = ReaderModel::new(Provider::Google, "gemini-test");
    let outcomes: Vec<_> = set
        .rows
        .iter()
        .map(|r| {
            (
                r.n,
                Ok(ExtractionOutcome::NoEffectSize {
                    reason: "test".into(),
                }),
            )
        })
        .collect();
    let card = score(&set, &outcomes);
    let s = card
        .reading_trust_score(
            &reader,
            dr_layer2::extract::GOLD_SET_SHA256,
            "2026-11-21".parse().unwrap(),
            None,
        )
        .unwrap();
    assert_eq!((s.gold_rows, s.attempted, s.proposed), (40, 40, 0));
    assert_eq!(
        s.fingerprint,
        dr_layer2::extract::reading_fingerprint(&reader).1
    );
    assert_eq!(
        s.precision_article_true(),
        None,
        "no precision, not a perfect one"
    );
    let trust = ReadingTrust::measured(s, &reader).unwrap();
    assert!(!trust.admits());
    assert!(trust.label().contains("fill nothing"), "{}", trust.label());
}

/// The trust gate admits a score only over this file, so the file is pinned
/// to the hash the gate checks; an edit to the gold set must change both.
#[test]
fn the_gold_set_is_the_one_the_trust_gate_names() {
    let bytes = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../bench/extract/effect_size_gold.yaml"),
    )
    .unwrap();
    assert_eq!(
        dr_layer2::extract::gold_set_sha256(&bytes),
        dr_layer2::extract::GOLD_SET_SHA256
    );
    assert_eq!(gold().rows.len(), dr_layer2::extract::GOLD_SET_ROWS);
}

/// A score over a copy of the gold set with rows removed is never written.
#[test]
fn a_score_over_another_gold_file_is_refused() {
    let mut set = gold();
    set.rows.retain(|r| r.n > 5);
    let reader = ReaderModel::new(Provider::Google, "gemini-test");
    let outcomes: Vec<_> = set
        .rows
        .iter()
        .map(|r| {
            (
                r.n,
                Ok(ExtractionOutcome::NoEffectSize {
                    reason: "test".into(),
                }),
            )
        })
        .collect();
    let card = score(&set, &outcomes);
    let err = card
        .reading_trust_score(&reader, "6a318a", "2026-11-21".parse().unwrap(), None)
        .unwrap_err();
    assert!(
        err.contains("not bench/extract/effect_size_gold.yaml"),
        "{err}"
    );
}
