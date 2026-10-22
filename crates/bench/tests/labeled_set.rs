//! The committed labeled set must load and must keep its honesty properties.

use dr_bench::labels::{LabelBasis, LabelVerdict, LabeledSet};
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root resolves")
}

fn load() -> LabeledSet {
    LabeledSet::from_yaml_file(repo_root().join("bench/labeled_set.yaml"))
        .expect("bench/labeled_set.yaml loads")
}

#[test]
fn the_committed_labeled_set_parses_and_validates() {
    let set = load();
    assert_eq!(set.entries.len(), 2);
    assert_eq!(set.runnable().count(), 2, "both anchors have curated cases");
}

#[test]
fn adss1_is_declared_unscorable_rather_than_given_invented_labels() {
    let set = load();
    let adss1 = set
        .entries
        .iter()
        .find(|e| e.entry_id == "BM-001")
        .expect("BM-001 present");

    assert_eq!(adss1.causal_gene_symbol, "ADSS1");
    assert!(adss1.labels.is_empty());
    let reason = adss1
        .unscorable_reason
        .as_ref()
        .expect("an empty label list must declare why");
    assert!(reason.contains("No curated indication"));
}

#[test]
fn metformin_is_not_a_labeled_positive_for_adss1() {
    // The lead under test must never appear as a known answer: a benchmark
    // that labels the hypothesis would score the pipeline against its own
    // premise.
    let set = load();
    for entry in &set.entries {
        if entry.disease.mondo_id == "MONDO:0014877" {
            assert!(
                entry.label_for("Metformin").is_none(),
                "metformin must not be a label on the ADSS1 entry"
            );
        }
    }
}

#[test]
fn the_cdkl5_pilot_positive_carries_an_effect_size_that_cannot_be_read_as_a_number() {
    let set = load();
    let cdkl5 = set
        .entries
        .iter()
        .find(|e| e.entry_id == "BM-002")
        .expect("BM-002 present");

    assert_eq!(cdkl5.positives().count(), 2);
    assert_eq!(cdkl5.negatives().count(), 0, "no curated negatives exist");

    let allopurinol = cdkl5.label_for("allopurinol").expect("allopurinol labeled");
    assert_eq!(allopurinol.verdict(), LabelVerdict::Positive);
    assert_eq!(
        allopurinol.basis,
        LabelBasis::UncontrolledOpenLabelCohort,
        "the n=9 pilot is a positive, but not a confirmatory one"
    );
    assert!(!allopurinol.basis.is_confirmatory());

    let effect = allopurinol
        .untunable_effect
        .as_ref()
        .expect("the pilot's effect size is recorded");
    assert!(effect.reported().contains("63.2"));
    assert!(effect.design().contains("caregiver-reported"));
    assert_eq!(effect.evaluable_n(), 8);

    // Ganaxolone, by contrast, is a confirmatory on-label positive.
    let ganaxolone = cdkl5.label_for("Ganaxolone").expect("ganaxolone labeled");
    assert_eq!(ganaxolone.basis, LabelBasis::MatrixOnLabel);
    assert!(ganaxolone.basis.is_confirmatory());
    assert!(ganaxolone.untunable_effect.is_none());
}

#[test]
fn every_label_carries_a_dated_provenance() {
    // Invariant 4: a case must be auditable months later.
    use dr_core::provenance::Provenance;
    let set = load();
    for entry in &set.entries {
        for label in &entry.labels {
            match &label.provenance {
                Provenance::Database { queried, .. } => {
                    assert_eq!(queried.date_naive().to_string(), "2026-10-22");
                }
                Provenance::Primary { .. } => {}
                other => panic!(
                    "label {} on {} has provenance {other:?}; a label needs a real source",
                    label.drug_name, entry.entry_id
                ),
            }
        }
    }
}
