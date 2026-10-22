//! The AbbVie 36K paralog screen against **real rows**, including both anchors.
//!
//! `D-023`. This dataset is the one `ARCHITECTURE.md` §3.1b always meant, and
//! unlike Dede 2020 it contains `CDKL2_CDKL5` and `ADSS1_ADSS2`. What it does
//! *not* contain is a context where CDKL5 is switched on, and these tests pin
//! the consequence: a screen cannot show that CDKL2 covers for CDKL5 in a lung
//! cancer line where neither gene is transcribed, and must not be allowed to
//! say it did.
//!
//! `CDKL1_CDKL5` is the row that makes the point sharpest. Its interaction
//! score is −1.53, which lands in the "sub-threshold buffering" band and would
//! score 0.60 — a confident-looking number manufactured entirely by an assay
//! that could not see the gene.

use dr_sources::paralog_redundancy::{
    EXPRESSION_FLOOR, ParalogRedundancyLibrary, RedundancyReading, score_from_records,
};

fn library() -> ParalogRedundancyLibrary {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/flister2024_h1299_excerpt.tsv");
    ParalogRedundancyLibrary::load_flister_2024_gi(&path).expect("the extract shape parses")
}

#[test]
fn both_anchor_pairs_are_in_this_screen() {
    // The reason this dataset was worth the download. Dede 2020 had neither.
    let lib = library();
    assert!(
        lib.lookup("CDKL5", "CDKL2").is_some(),
        "CDKL5/CDKL2 missing"
    );
    assert!(
        lib.lookup("ADSS1", "ADSS2").is_some(),
        "ADSS1/ADSS2 missing"
    );
    assert!(lib.dataset_label().contains("Flister 2024"));
}

#[test]
fn the_adss1_anchor_gets_a_real_measurement() {
    // Both genes expressed in H1299 (4.25, 5.13), diff_z -1.134: the double
    // knockout is worse than expected from the singles.
    let lib = library();
    match score_from_records(lib.lookup("ADSS1", "ADSS2").unwrap()).unwrap() {
        RedundancyReading::Measured { score, summary, .. } => {
            assert!(score > 0.0, "scored {score}");
            assert!(summary.contains("informative context"), "{summary}");
            assert!(summary.contains("-1.134"), "{summary}");
        }
        other => panic!("ADSS1/ADSS2 should be a measurement, got {other:?}"),
    }
}

#[test]
fn the_cdkl5_anchor_is_uninformative_not_negative() {
    // CDKL5 = 0.33, CDKL2 = 0.68 in NCI-H1299. Neither gene is on, so the
    // near-zero interaction score is what an unexpressed pair always produces.
    // Reporting that as "no buffering" would retire this project's central
    // hypothesis on the strength of an experiment incapable of testing it.
    let lib = library();
    match score_from_records(lib.lookup("CDKL5", "CDKL2").unwrap()).unwrap() {
        RedundancyReading::NotInformative { reason } => {
            assert!(reason.contains("expression floor"), "{reason}");
            assert!(reason.contains("not a negative result"), "{reason}");
            assert!(
                reason.contains("CDKL5=0.33"),
                "must show the values: {reason}"
            );
        }
        other => panic!("CDKL5/CDKL2 must not yield a score: {other:?}"),
    }
}

#[test]
fn a_buffering_looking_score_is_still_suppressed_when_the_gene_is_off() {
    // CDKL1/CDKL5 scores -1.53, inside the sub-threshold buffering band. It
    // would produce 0.60 ungated. CDKL5 is at 0.33, so it produces nothing.
    // This is the test that would catch someone "simplifying" the gate away.
    let lib = library();
    let recs = lib.lookup("CDKL1", "CDKL5").unwrap();
    assert!(
        recs[0].per_context[0].score < -1.5,
        "precondition: the raw score looks like buffering"
    );
    assert!(
        !recs[0].per_context[0].is_informative(EXPRESSION_FLOOR),
        "precondition: the context is not informative"
    );
    match score_from_records(recs).unwrap() {
        RedundancyReading::NotInformative { .. } => {}
        other => panic!("a -1.53 score from an unexpressed gene must not be reported: {other:?}"),
    }
}

#[test]
fn strongest_ignores_contexts_the_assay_could_not_see() {
    // `strongest` feeds the score, so it has to filter on expression too, not
    // just the final branch.
    let lib = library();
    let recs = lib.lookup("CDKL1", "CDKL5").unwrap();
    assert_eq!(
        recs[0].strongest(),
        None,
        "an uninformative context must not supply the strongest score"
    );
}
