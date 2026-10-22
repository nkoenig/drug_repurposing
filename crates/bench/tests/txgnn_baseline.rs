//! Benchmark entries #1 and #2, against the real TxGNN output on disk.
//!
//! `ARCHITECTURE.md` §7: "File the TxGNN runs as entries #1 and #2 now. Input
//! (gene + node ID + merge status), known answer, Engine K percentile, verdict
//! = miss (expected)."
//!
//! These assertions read the committed prediction CSVs rather than restating
//! the summary text, so if the files are ever regenerated the numbers quoted
//! throughout the docs stop matching and these tests say so.

use dr_bench::baseline::TxgnnArm;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root resolves")
}

#[test]
fn entry_1_adss1_myopathy_txgnn_buries_metformin() {
    let arm = TxgnnArm::load(
        repo_root().join("txgnn/results/adss1_node1_idx15381_indication.csv"),
        "txgnn:indication",
    )
    .expect("ADSS1 indication CSV loads");

    assert_eq!(arm.of_total(), 7957, "TxGNN scored all 7,957 drugs");

    // The known answer, and the expected miss.
    let metformin = arm.lookup("Metformin").expect("metformin was scored");
    assert_eq!(metformin.rank, 7408);
    assert!(
        metformin.is_poorly_ranked(100),
        "the whole point of entry #2: bottom decile, not top 100"
    );
    let pct = metformin.percentile.expect("percentile present");
    assert!(
        (pct - 6.912_152_821_415_107).abs() < 1e-9,
        "percentile {pct}"
    );

    // Case-insensitive lookup, since engines emit varied spellings.
    assert_eq!(arm.lookup("METFORMIN").unwrap().rank, 7408);
    assert_eq!(arm.lookup("  metformin ").unwrap().rank, 7408);

    // A drug TxGNN ranks highly on this node, for contrast: the KG is not
    // uniformly wrong, it is wrong about the paralog route specifically.
    assert_eq!(arm.lookup("Oxypurinol").unwrap().rank, 359);
}

#[test]
fn entry_2_cdkl5_disorder_txgnn_buries_allopurinol_and_tops_clozapine() {
    let arm = TxgnnArm::load(
        repo_root().join("txgnn/results-initial/cdkl5_node1_idx35_indication.csv"),
        "txgnn:indication",
    )
    .expect("CDKL5 indication CSV loads");

    assert_eq!(arm.of_total(), 7957);

    let allopurinol = arm.lookup("Allopurinol").expect("allopurinol was scored");
    assert_eq!(allopurinol.rank, 7077);
    assert!(allopurinol.is_poorly_ranked(100));

    // And the drug it ranks #1 is the one Layer 3 rejects on an FDA Boxed
    // Warning for dose-related seizures. A baseline's top hit being a
    // contraindication is the clearest statement of why Engine K is demoted.
    let clozapine = arm.lookup("Clozapine").expect("clozapine was scored");
    assert_eq!(clozapine.rank, 1);
    assert!(!clozapine.is_poorly_ranked(100));
}

#[test]
fn a_drug_the_run_never_scored_is_absent_rather_than_ranked_last() {
    let arm = TxgnnArm::load(
        repo_root().join("txgnn/results/adss1_node1_idx15381_indication.csv"),
        "txgnn:indication",
    )
    .unwrap();
    assert!(arm.lookup("NotARealDrugName").is_none());
}
