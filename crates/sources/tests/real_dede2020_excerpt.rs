//! The redundancy loader against **real published rows**, not synthetic ones.
//!
//! The unit tests in `paralog_redundancy` use hand-written fixtures, which
//! verify the arithmetic but would keep passing if the published file's shape
//! were different from what the parser assumes. These rows are copied verbatim
//! from Dede et al. 2020 Additional file 3 (`PMID:33059726`, CC BY 4.0) and are
//! the actual bytes the parser has to survive.
//!
//! They also pin the distinction `D-022` is built around: `ABL1/ABL2` was
//! screened and showed no interaction, while `CDKL5/CDKL2` is absent from this
//! dataset entirely. Since `D-024` the first comes back as a `NullResult` for
//! Layer 1 to judge against the case's tissue, rather than as a low score.

use chrono::Utc;
use dr_sources::paralog_redundancy::{
    ParalogRedundancyLibrary, RedundancyReading, RedundancyTier, SYNTHETIC_LETHAL_ZDLFC,
    score_from_records,
};

/// Dede 2020 reports no expression, so every context is informative and every
/// lookup here is a measurement.
fn measured(records: &[dr_sources::paralog_redundancy::RedundancyRecord]) -> (f64, String) {
    match score_from_records(records).expect("a record exists") {
        RedundancyReading::Measured { score, summary, .. } => (score, summary),
        other => panic!("expected a measurement, got {other:?}"),
    }
}

fn library() -> ParalogRedundancyLibrary {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/dede2020_zdlfc_excerpt.tsv");
    ParalogRedundancyLibrary::load_dede_2020_zdlfc(&path, Utc::now())
        .expect("the published file shape parses")
}

#[test]
fn the_published_file_shape_parses_including_its_attribution_header() {
    let lib = library();
    assert_eq!(lib.len(), 5, "five real pairs in the excerpt");
    assert!(lib.dataset_label().contains("Dede 2020"));
}

#[test]
fn a_real_synthetic_lethal_pair_scores_high_and_cites_its_contexts() {
    // CNOT7/CNOT8: -5.194, -6.953, -7.569. Below the authors' -3 threshold in
    // all three cell lines.
    let lib = library();
    let recs = lib
        .lookup("CNOT7", "CNOT8")
        .expect("present in the excerpt");
    assert_eq!(recs[0].tier, RedundancyTier::MeasuredDoubleKnockout);
    assert!(recs[0].strongest().unwrap() < SYNTHETIC_LETHAL_ZDLFC);
    assert_eq!(recs[0].contexts_below(SYNTHETIC_LETHAL_ZDLFC).len(), 3);

    let (score, summary) = measured(recs);
    assert!(score > 0.9, "scored {score}");
    assert!(summary.contains("synthetic lethal in 3/3"), "{summary}");
    assert!(summary.contains("A549"), "{summary}");
    assert!(format!("{:?}", recs[0].provenance).contains("33059726"));
}

#[test]
fn a_real_screened_pair_with_no_interaction_comes_back_as_a_null_not_a_score() {
    // ABL1/ABL2: 0.088, 0.887, 0.080. The double knockout is no worse than
    // expected. That is a finding about ABL1/ABL2 *for cancer-cell fitness*,
    // and `D-024` is why it is not handed over as a score: whether a null from
    // a proliferation screen counts against a pair depends on the case's
    // tissue, which only Layer 1 knows.
    let lib = library();
    match score_from_records(lib.lookup("ABL1", "ABL2").unwrap()).unwrap() {
        RedundancyReading::NullResult { score, summary, .. } => {
            assert!(score < 0.1, "scored {score}");
            assert!(summary.contains("no interaction detected"), "{summary}");
        }
        other => panic!("expected a null result, got {other:?}"),
    }
}

#[test]
fn neither_anchor_pair_is_in_the_screen() {
    // The finding `D-022` records, asserted so it cannot quietly stop being
    // true: if a future dataset covers these, this test fails and someone has
    // to come and update the decision record that says it does not.
    let lib = library();
    for (a, b) in [
        ("CDKL5", "CDKL2"),
        ("ADSS1", "ADSS2"),
        ("ADSSL1", "ADSS"), // the pre-HGNC-rename spellings (`D-014`)
    ] {
        assert!(
            lib.lookup(a, b).is_none(),
            "{a}/{b} is now covered — D-022 and ARCHITECTURE.md §3.1b need updating"
        );
    }
}

#[test]
fn a_renamed_symbol_still_finds_its_pair() {
    // Guards the `D-014` trap directly: looking up by a symbol list containing
    // a historical spelling must hit the same record. Using ABL1/ABL2 with a
    // fabricated alias list, since the excerpt has no renamed pair.
    let lib = library();
    let found = lib.lookup_with_aliases(&["SOME_OLD_NAME", "ABL1"], &["ABL2"]);
    assert!(
        found.is_some(),
        "alias-expanded lookup missed a pair the exact lookup finds"
    );
    // And order-insensitivity, which is the other way this silently misses.
    assert!(lib.lookup_with_aliases(&["ABL2"], &["ABL1"]).is_some());
}
