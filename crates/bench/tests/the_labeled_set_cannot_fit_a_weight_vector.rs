//! `ARCHITECTURE.md` §9 makes Phase 3's first item conditional — "trainable
//! weights **once the labeled set supports it**" — and `D-072` evaluates the
//! condition. This file pins the evaluation to the labeled sets as they are
//! committed, so the answer is a measurement over files in this repository
//! rather than a claim in a decision record.
//!
//! The measured answer: the generated set names **0** paralog answers across
//! 32 entries, because its labels are drugs; the anchor set names **2**, of
//! which one is a field of one and both rest on a paper that also feeds a
//! dimension being ranked. One informative ranking, against twelve.
//!
//! Two of these tests pin counts. That is deliberate and it is the same device
//! as `bench/extract/effect_size_gold.yaml`'s count guard: a paralog answer is
//! hand-curation with no upstream source, so one appearing without this file
//! changing is a label someone added without saying where it came from.

use std::path::{Path, PathBuf};

use dr_bench::labels::LabeledSet;
use dr_bench::rank_support::measure;
use dr_rank::{Arm, DimensionScores, FitRefusal, LabeledRanking};

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn set(rel: &str) -> LabeledSet {
    LabeledSet::from_yaml_file(repo(rel)).unwrap()
}

#[test]
fn the_generated_set_labels_drugs_and_therefore_constrains_no_weight() {
    let s = measure(
        &set("bench/labeled_set_matrix.yaml"),
        "bench/labeled_set_matrix.yaml",
        Arm::NotRecorded,
        &[],
    );
    assert_eq!(s.support.entries, 32);
    assert_eq!(
        s.support.no_answer, 32,
        "a drug label names a compound, not the target it should have been \
         reached through; if an answer has appeared here, say in this test \
         where it came from"
    );
    assert_eq!(s.support.informative, 0);
    assert_eq!(s.support.pairwise_constraints, 0);
    assert_eq!(s.sufficiency.required, 12);
    assert_eq!(s.sufficiency.shortfall(), 12);
    assert!(!s.sufficiency.is_sufficient());
}

#[test]
fn the_anchor_set_carries_the_only_two_recorded_answers() {
    let s = measure(
        &set("bench/labeled_set.yaml"),
        "bench/labeled_set.yaml",
        Arm::NotRecorded,
        &[],
    );
    assert_eq!(s.support.entries, 2);
    assert_eq!(s.support.no_answer, 0);
    // No Layer 1 report supplied, so the field size is unknown rather than
    // zero (`D-046`): an answer that has not been ranked against anything is
    // not an answer that failed.
    assert_eq!(s.support.field_not_measured, 2);
    assert_eq!(s.support.informative, 0);
    // Circularity is measured against a Layer 1 report, so with none supplied
    // neither answer is claimed circular and neither is claimed independent
    // (`D-023`). This assertion used to read "both answers are circular", off
    // a hand-set YAML boolean that nothing checked -- and it was wrong on
    // BM-001, whose citation feeds `CURATED_LITERATURE_MEASUREMENTS` (Layer
    // 2's Slot 2) and none of the seven ranked dimensions.
    assert!(s.answers_sharing_a_source.is_empty());
    assert!(s.answers_with_an_independent_source.is_empty());
    assert_eq!(s.support.shares_a_causal_gene, 0);
}

#[test]
fn the_generated_set_repeats_disease_genes_so_a_gene_cannot_be_counted_twice() {
    // IDUA appears three times and MECP2 twice in the generated set, and a
    // Layer 1 report is matched to an entry by gene symbol. Pinned here
    // because `D-019`'s population rule is the whole point of this module:
    // one run of one gene is one informative ranking, and the bar of twelve
    // must not be reachable by duplicating a gene instead of curating an
    // answer. If these counts change, the generator changed.
    let set = set("bench/labeled_set_matrix.yaml");
    let mut genes: Vec<String> = set
        .entries
        .iter()
        .map(|e| e.causal_gene_symbol.to_ascii_uppercase())
        .collect();
    genes.sort();
    let total = genes.len();
    genes.dedup();
    assert_eq!(total, 32);
    assert_eq!(genes.len(), 29, "32 entries over 29 distinct disease genes");
}

#[test]
fn a_field_of_one_and_a_contested_field_are_counted_apart() {
    // The anchors' two shapes, as small synthetic rankings. ADSS1 returns
    // exactly one human paralog from Compara, so every weight vector ranks
    // ADSS2 first and the entry constrains nothing; CDKL5 returns 25 rivals,
    // so its answer does constrain a vector.
    let degenerate = LabeledRanking {
        entry_id: "BM-001".into(),
        labeled_set: "fixture".into(),
        arm: Arm::NotRecorded,
        answer: 0,
        candidates: vec![DimensionScores([Some(0.8); 7])],
    };
    let contested = LabeledRanking {
        entry_id: "BM-002".into(),
        labeled_set: "fixture".into(),
        arm: Arm::NotRecorded,
        answer: 0,
        candidates: vec![
            DimensionScores([Some(0.8); 7]),
            DimensionScores([Some(0.5); 7]),
        ],
    };

    let err = dr_rank::split(vec![degenerate.clone(), contested.clone()], 1).unwrap_err();
    let FitRefusal::InsufficientLabels {
        have,
        required,
        support,
        ..
    } = err
    else {
        panic!("expected an insufficiency, got {err:?}");
    };
    assert_eq!(have, 1);
    assert_eq!(required, 12);
    assert_eq!(support.degenerate, 1);
    assert_eq!(support.informative, 1);
}

#[test]
fn a_fit_across_the_two_labeled_sets_is_refused_before_it_is_counted() {
    // The sets are deliberately not merged (`D-019`): one is two hand-read
    // anchors measuring a mechanistic route, the other 32 generated entries
    // measuring breadth. A fit over both would report one number over two
    // populations, which is the error this repository has made most often.
    let mut rankings: Vec<LabeledRanking> = (0..12)
        .map(|i| LabeledRanking {
            entry_id: format!("E{i:02}"),
            labeled_set: "bench/labeled_set.yaml".into(),
            arm: Arm::NotRecorded,
            answer: 0,
            candidates: vec![
                DimensionScores([Some(0.9); 7]),
                DimensionScores([Some(0.1); 7]),
            ],
        })
        .collect();
    // Enough to fit, until one row comes from the other set.
    assert!(dr_rank::split(rankings.clone(), 1).is_ok());
    rankings[0].labeled_set = "bench/labeled_set_matrix.yaml".into();
    assert!(matches!(
        dr_rank::split(rankings, 1).unwrap_err(),
        FitRefusal::MixedLabeledSets { .. }
    ));
}
