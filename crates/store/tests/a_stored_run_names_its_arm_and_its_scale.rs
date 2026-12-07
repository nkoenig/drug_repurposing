//! `D-072`: schema version 2, and what it is for.
//!
//! Version 1 recorded the arm and the weight vector in exactly one place --
//! inside `command`, as free text. So the question this repository asks of
//! every figure it prints ("which arm, and on what scale") could be answered
//! about a stored run only by parsing a command line, and a store holding both
//! arms answered a candidate query by silently mixing them. `D-044` is the
//! decision that makes the arm part of what a measurement means; these tests
//! make it part of what the store holds.
//!
//! The disclosure tests are the other half, and a different question: not what
//! a run means, but what a file holds about a person before someone shares it.

use dr_layer3::Layer3Report;
use dr_rank::{Arm, WeightVector};
use dr_store::{EvidenceStore, RunMeta, SCHEMA_VERSION, StoreError};

fn report(name: &str) -> Layer3Report {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The same fixture with one withheld candidate's target renamed.
///
/// `record_case` indexes `gene_names` from candidate target symbols, so this
/// is how a hostile string gets into the table that `by_gene` resolves
/// against -- and therefore how the one constructed query whose interpolated
/// text is not a `const` of `crates/store/src/lib.rs` is reached at all.
fn report_with_target_named(name: &str, symbol: &str) -> Layer3Report {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    v["withheld_candidates"][0]["target"]["symbol"] = serde_json::json!(symbol);
    serde_json::from_value(v).unwrap()
}

fn meta(command: &str, arm: Arm) -> RunMeta {
    RunMeta {
        started_at: "2026-11-16T05:29:00Z".parse().unwrap(),
        command: command.into(),
        dr_version: "0.1.0".into(),
        cache_dir: "./.dr-cache".into(),
        cache_date: "2026-11-16".parse().unwrap(),
        arm,
        weights: WeightVector::designed(),
        inputs: None,
    }
}

async fn store() -> (tempfile::TempDir, EvidenceStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = EvidenceStore::open(dir.path().join("evidence.sqlite"))
        .await
        .unwrap();
    (dir, store)
}

#[tokio::test]
async fn a_run_records_which_arm_it_was_and_which_scale_it_used() {
    let (_dir, store) = store().await;
    store
        .begin_run(&meta("dr layer3 run cases/cdkl5_n1.yaml", Arm::Curated))
        .await
        .unwrap();
    store
        .begin_run(&meta(
            "dr --no-curated layer3 run cases/cdkl5_n1.yaml",
            Arm::Blinded,
        ))
        .await
        .unwrap();

    let runs = store.runs().await.unwrap();
    assert_eq!(runs.len(), 2);
    // Newest first.
    assert_eq!(runs[0].arm, "blinded");
    assert_eq!(runs[1].arm, "curated");

    // The vector round-trips as a vector, not as prose, so a later reader can
    // check a figure against the scale that produced it.
    let w: WeightVector = serde_json::from_str(&runs[0].weights).unwrap();
    assert_eq!(w, WeightVector::designed());
    assert!(w.is_designed());
}

#[tokio::test]
async fn a_run_whose_arm_was_not_recorded_is_refused() {
    // `Arm::NotRecorded` is honest about a Layer 1 paralog ranking, which the
    // flag never reaches. It is not honest about a Layer 3 run: `--no-curated`
    // reaches Layer 2 and Layer 3, so the arm is always known there, and
    // writing "not recorded" would turn a fact the process holds into a gap in
    // the record someone later reads as "curated" by default.
    let (_dir, store) = store().await;
    let err = store
        .begin_run(&meta("dr layer3 run", Arm::NotRecorded))
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::ArmNotRecorded(_)), "{err}");
    assert!(store.runs().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_store_from_before_the_arm_was_recorded_is_refused_not_migrated() {
    // Filling `arm` and `weights` in from a version 1 row would mean inferring
    // them from the `command` string. Invariant 2's shape: a provenance that
    // was never recorded does not become one by being derived.
    assert_eq!(SCHEMA_VERSION, 3);
    // Version 1 specifically: version 2 is migrated in place, because the
    // columns schema 3 adds are new facts and not inferred from old ones.
    const V1: i64 = 1;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.sqlite");
    {
        use sqlx::ConnectOptions;
        let mut conn = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .connect()
            .await
            .unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("PRAGMA user_version = {}", V1)))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let Err(err) = EvidenceStore::open(&path).await else {
        panic!("a version {} store must be refused", V1);
    };
    assert!(
        matches!(err, StoreError::UnknownSchema { found, .. } if found == V1),
        "{err}"
    );
}

#[tokio::test]
async fn disclosure_says_what_the_file_holds_about_a_patient() {
    let (_dir, store) = store().await;
    let run = store
        .begin_run(&meta("dr layer3 run cases/cdkl5_n1.yaml", Arm::Curated))
        .await
        .unwrap();
    let cdkl5 = report("cdkl5_n1");
    store
        .record_case(run, Some("BM-002"), &cdkl5)
        .await
        .unwrap();

    let rows = store.disclosure().await.unwrap();
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(r.case_id, "cdkl5_n1");
    assert_eq!(r.entry_id.as_deref(), Some("BM-002"));
    assert!(r.case_recorded);
    assert!(r.holds_personal_detail());
    // The N=1 anchor case: nine phenotype accessions and seven failed
    // antiepileptics, both of which travel into the store inside the report.
    assert_eq!(r.hpo_terms, cdkl5.case.phenotypes_hpo.len());
    assert_eq!(r.prior_treatments, cdkl5.case.prior_treatments.len());
    assert!(r.hpo_terms > 0 && r.prior_treatments > 0);
    for f in ["sex", "age_at_onset", "variant_hgvs"] {
        assert!(
            r.personal_fields
                .iter()
                .chain(r.diagnosis_fields.iter())
                .any(|x| x == f),
            "{f} missing from {r:?}"
        );
    }
}

#[tokio::test]
async fn a_case_with_no_stored_report_is_unexamined_and_not_empty() {
    // `D-023` at the disclosure boundary. A row of zeroes from a report that
    // could not be read looks exactly like a case carrying nothing about
    // anybody, and the second is what a person about to share a file would act
    // on.
    let (_dir, store) = store().await;
    let run = store
        .begin_run(&meta("dr layer3 run cases/adss1.yaml", Arm::Curated))
        .await
        .unwrap();
    store
        .record_case_failure(run, Some("BM-001"), "adss1", "upstream 500")
        .await
        .unwrap();

    let rows = store.disclosure().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].case_recorded);
    assert!(!rows[0].holds_personal_detail());
    assert_eq!(rows[0].hpo_terms, 0);
}

#[tokio::test]
async fn a_query_value_is_bound_and_never_interpolated() {
    // `sqlx` 0.9 requires every constructed query to be audited for injection
    // (`AssertSqlSafe`). The audit says the only interpolated values are this
    // crate's own `const` fragments; this is that claim exercised rather than
    // asserted.
    let (_dir, store) = store().await;
    let run = store
        .begin_run(&meta("dr layer3 run cases/cdkl5_n1.yaml", Arm::Curated))
        .await
        .unwrap();
    store
        .record_case(run, Some("BM-002"), &report("cdkl5_n1"))
        .await
        .unwrap();

    for hostile in [
        "CDKL2' OR '1'='1",
        "x'); DROP TABLE candidates; --",
        "x\" UNION SELECT * FROM runs --",
    ] {
        assert!(store.by_compound(hostile).await.unwrap().is_empty());
        // Resolves to nothing, so this returns before the constructed query is
        // built -- which is why it is not on its own a test of that query.
        assert!(store.by_gene(hostile).await.unwrap().candidates.is_empty());
    }
    // Still here, still answering.
    assert!(!store.by_gene("CDKL2").await.unwrap().candidates.is_empty());
}

#[tokio::test]
async fn a_hostile_gene_name_that_resolves_still_only_ever_binds() {
    // `by_gene` builds its candidate query with `format!`, interpolating a
    // generated `?, ?, ...` placeholder list -- the one `AssertSqlSafe` site in
    // this crate whose interpolated text is not a `const` of its own file. The
    // test above cannot reach it: a hostile string resolves to no accession and
    // the function returns early, so the assertion passed without the query
    // ever being constructed.
    //
    // Recording a candidate whose target symbol IS the hostile string puts it
    // in `gene_names`, so the lookup resolves, the placeholder list is built,
    // and the hostile value travels as a bound parameter.
    let hostile = "CDKL2'); DROP TABLE candidates; --";
    let (_dir, store) = store().await;
    let run = store
        .begin_run(&meta("dr layer3 run cases/cdkl5_n1.yaml", Arm::Curated))
        .await
        .unwrap();
    store
        .record_case(
            run,
            Some("BM-002"),
            &report_with_target_named("cdkl5_n1", hostile),
        )
        .await
        .unwrap();

    let answer = store.by_gene(hostile).await.unwrap();
    assert_eq!(
        answer.matches.len(),
        1,
        "the hostile name must resolve, or this test is the vacuous one again: {answer:?}"
    );
    assert!(
        !answer.candidates.is_empty(),
        "the constructed query must have run: {answer:?}"
    );
    // The table the payload tried to drop is still there and still answers.
    assert!(!store.by_gene("CDKL5").await.unwrap().matches.is_empty());
    assert!(!store.runs().await.unwrap().is_empty());
}
