//! The evidence store over two real Layer 3 reports: the CDKL5 and ADSS1
//! anchors as `dr layer3 run --format json` wrote them (fixtures captured
//! 2026-11-16, with `--ema` and `--redundancy`).
//!
//! The question `OQ-7` exists for is "which candidates rested on this PMID",
//! asked of past runs. These tests ask it, and the gene question through a
//! retired symbol, which is where a symbol-keyed store would fail silently
//! (invariant 3).

use dr_layer3::Layer3Report;
use dr_store::{EvidenceStore, RunMeta, SCHEMA_VERSION, StoreError};

fn report(name: &str) -> Layer3Report {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn meta(command: &str) -> RunMeta {
    RunMeta {
        started_at: "2026-11-16T05:29:00Z".parse().unwrap(),
        command: command.into(),
        dr_version: "0.1.0".into(),
        cache_dir: "./.dr-cache".into(),
        cache_date: "2026-11-16".parse().unwrap(),
        arm: dr_rank::Arm::Curated,
        weights: dr_rank::WeightVector::designed(),
        inputs: None,
    }
}

/// Both anchors recorded under one run, the way `bench run --live` records.
async fn seeded() -> (tempfile::TempDir, EvidenceStore, Layer3Report, Layer3Report) {
    let dir = tempfile::tempdir().unwrap();
    let store = EvidenceStore::open(dir.path().join("evidence.sqlite"))
        .await
        .unwrap();
    let cdkl5 = report("cdkl5_n1");
    let adss1 = report("adss1");
    let run = store.begin_run(&meta("dr bench run --live")).await.unwrap();
    store
        .record_case(run, Some("BM-002"), &cdkl5)
        .await
        .unwrap();
    store
        .record_case(run, Some("BM-001"), &adss1)
        .await
        .unwrap();
    store
        .finish_run(run, "2026-11-16T05:40:00Z".parse().unwrap())
        .await
        .unwrap();
    (dir, store, cdkl5, adss1)
}

#[tokio::test]
async fn every_emitted_and_withheld_candidate_is_recorded_once() {
    let (_dir, store, cdkl5, adss1) = seeded().await;
    let runs = store.runs().await.unwrap();
    assert_eq!(runs.len(), 1);
    let r = &runs[0];
    assert_eq!(r.cases, 2);
    assert_eq!(r.failed_cases, 0);
    assert_eq!(
        r.emitted as usize,
        cdkl5.emitted_candidates.len() + adss1.emitted_candidates.len()
    );
    assert_eq!(
        r.withheld as usize,
        cdkl5.withheld_candidates.len() + adss1.withheld_candidates.len()
    );
    assert!(r.finished_at.is_some());
}

#[tokio::test]
async fn a_pmid_query_finds_every_emitted_candidate_whose_slots_cite_it() {
    let (_dir, store, cdkl5, adss1) = seeded().await;
    // Every PMID any emitted slot cites, read from the reports themselves.
    for (case, rep) in [("cdkl5", &cdkl5), ("adss1", &adss1)] {
        for v in &rep.emitted_candidates {
            let c = &v.candidate;
            for p in [
                &c.target_justification().provenance,
                c.compound_to_target().provenance(),
                &c.tissue_context().provenance,
            ] {
                if let dr_core::provenance::Provenance::Primary { pmid, .. } = p {
                    let hits = store.by_pmid(pmid.get()).await.unwrap();
                    assert!(
                        hits.iter().any(|h| h.candidate.outcome == "emitted"
                            && h.candidate.compound_name == c.compound().name()
                            && h.candidate.target_accession == c.target().accession().to_string()
                            && h.role.starts_with("slot")),
                        "{case}: {pmid} cited by {} -> {} was not found: {hits:#?}",
                        c.compound().name(),
                        c.target().symbol()
                    );
                }
            }
        }
    }
    // A PMID nothing cites finds nothing, and says nothing more.
    assert!(store.by_pmid(1).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_gene_is_found_by_its_retired_symbol_and_the_answer_says_so() {
    let (_dir, store, _cdkl5, adss1) = seeded().await;
    // HGNC renamed ADSS to ADSS2 (invariant 3). A store keyed on today's
    // symbol would answer "nothing" to a query in a pre-2021 paper's terms.
    let retired: Vec<(String, String)> = adss1
        .withheld_candidates
        .iter()
        .map(|w| &w.target)
        .chain(
            adss1
                .emitted_candidates
                .iter()
                .map(|v| v.candidate.target()),
        )
        .flat_map(|g| {
            g.prior_symbols()
                .iter()
                .map(|p| (p.clone(), g.accession().to_string()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        !retired.is_empty(),
        "the ADSS1 fixture carries no target with a prior symbol; this test needs one"
    );
    for (prior, accession) in retired {
        let ans = store.by_gene(&prior).await.unwrap();
        let m = ans
            .matches
            .iter()
            .find(|m| m.accession == accession)
            .unwrap_or_else(|| panic!("{prior} did not resolve to {accession}: {ans:#?}"));
        // Strictly: the query was the retired name, so that is what matched
        // and it must be reported as retired. `!current || name != prior`
        // would pass whenever either half held and assert almost nothing.
        assert_eq!(m.matched_name, prior);
        assert!(
            !m.is_current_symbol,
            "{prior} matched but was not reported as a retired name"
        );
        assert!(
            ans.candidates
                .iter()
                .any(|c| c.target_accession == accession),
            "{prior}: no candidate on {accession}"
        );
    }
}

#[tokio::test]
async fn a_gene_query_by_accession_names_the_gene_once() {
    let (_dir, store, cdkl5, _adss1) = seeded().await;
    let acc = cdkl5.disease_gene.accession().to_string();
    let ans = store.by_gene(&acc).await.unwrap();
    assert_eq!(ans.matches.len(), 1, "{ans:#?}");
    assert_eq!(ans.matches[0].matched_name, cdkl5.disease_gene.symbol());
    assert!(ans.matches[0].is_current_symbol);
    // Every candidate of the CDKL5 case is reachable through its disease gene.
    let n = cdkl5.emitted_candidates.len() + cdkl5.withheld_candidates.len();
    assert!(ans.candidates.len() >= n, "{} < {n}", ans.candidates.len());
}

#[tokio::test]
async fn a_compound_query_ignores_case() {
    let (_dir, store, cdkl5, _adss1) = seeded().await;
    let Some(v) = cdkl5.emitted_candidates.first() else {
        panic!("the CDKL5 fixture emits nothing; this test needs an emission")
    };
    let name = v.candidate.compound().name().to_ascii_uppercase();
    let rows = store.by_compound(&name).await.unwrap();
    assert!(rows.iter().any(|r| r.outcome == "emitted"), "{rows:#?}");
}

#[tokio::test]
async fn the_stored_report_is_the_report() {
    let (_dir, store, cdkl5, _adss1) = seeded().await;
    let json = store.report_json(1).await.unwrap().expect("case report 1");
    let back: Layer3Report = serde_json::from_str(&json).unwrap();
    assert_eq!(back, cdkl5);
}

#[tokio::test]
async fn a_failed_case_and_an_unfinished_run_are_visible() {
    let dir = tempfile::tempdir().unwrap();
    let store = EvidenceStore::open(dir.path().join("s.sqlite"))
        .await
        .unwrap();
    let run = store.begin_run(&meta("dr bench run --live")).await.unwrap();
    store
        .record_case_failure(
            run,
            Some("BM-M007"),
            "bench/cases/x.yaml",
            "api.fda.gov 503",
        )
        .await
        .unwrap();
    let r = &store.runs().await.unwrap()[0];
    assert_eq!((r.cases, r.failed_cases), (1, 1));
    assert!(
        r.finished_at.is_none(),
        "a run that stopped part-way says so"
    );
    assert!(store.report_json(1).await.unwrap().is_none());
}

#[tokio::test]
async fn a_query_never_creates_a_store_and_a_newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("typo.sqlite");
    assert!(matches!(
        EvidenceStore::open_existing(&missing).await,
        Err(StoreError::NoStore { .. })
    ));
    assert!(!missing.exists());

    let path = dir.path().join("future.sqlite");
    drop(EvidenceStore::open(&path).await.unwrap());
    {
        use sqlx::ConnectOptions;
        let mut conn = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&path)
            .connect()
            .await
            .unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "PRAGMA user_version = {}",
            SCHEMA_VERSION + 1
        )))
        .execute(&mut conn)
        .await
        .unwrap();
    }
    assert!(matches!(
        EvidenceStore::open(&path).await,
        Err(StoreError::UnknownSchema { found, .. }) if found == SCHEMA_VERSION + 1
    ));
}

#[tokio::test]
async fn reopening_a_store_keeps_its_runs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.sqlite");
    {
        let store = EvidenceStore::open(&path).await.unwrap();
        let run = store.begin_run(&meta("dr layer3 run")).await.unwrap();
        store
            .record_case(run, None, &report("adss1"))
            .await
            .unwrap();
    }
    let store = EvidenceStore::open_existing(&path).await.unwrap();
    assert_eq!(store.runs().await.unwrap().len(), 1);
}

/// A symbol two recorded genes have carried resolves to both, and every
/// candidate is still returned exactly once.
///
/// Measured before the fix: a case whose disease gene and whose target both
/// answered to the queried name returned **27 rows for 16 recorded
/// candidates**, because the query ran once per accession and a candidate
/// satisfying both was collected twice. A store that over-counts what rested
/// on a gene is `D-019`'s population error wearing a new hat.
#[tokio::test]
async fn one_name_on_two_genes_returns_each_candidate_once() {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/adss1.json"
    ))
    .unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&raw).unwrap();
    // ADSS is already ADSS2's prior symbol; give the disease gene the same
    // one, so the name resolves to two accessions in one case.
    v["disease_gene"]["prior_symbols"] = serde_json::json!(["ADSS"]);
    let rep: Layer3Report = serde_json::from_value(v).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let store = EvidenceStore::open(dir.path().join("s.sqlite"))
        .await
        .unwrap();
    let run = store.begin_run(&meta("dr layer3 run")).await.unwrap();
    let recorded = store.record_case(run, None, &rep).await.unwrap();

    let ans = store.by_gene("ADSS").await.unwrap();
    assert_eq!(
        ans.matches.len(),
        2,
        "the name is carried by two genes: {:#?}",
        ans.matches
    );
    assert_eq!(
        ans.candidates.len(),
        recorded.candidates,
        "every recorded candidate exactly once"
    );
}
