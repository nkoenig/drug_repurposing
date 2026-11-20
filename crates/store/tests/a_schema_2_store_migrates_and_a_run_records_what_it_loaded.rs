//! Schema 3 adds what a run's inputs were, how many of its requests were
//! cached, live, absent or failed, and its Layer 1 report. A store recorded
//! under schema 2 must keep its runs, and read them back with those three
//! things *not recorded* -- never as "no inputs" or "nothing failed", which
//! are claims about the run rather than about the store (`D-023`).

use dr_layer3::Layer3Report;
use dr_store::{EvidenceStore, RunId, RunMeta, SCHEMA_VERSION, TrafficRecord};

fn report(name: &str) -> Layer3Report {
    let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn meta(inputs: Option<&str>) -> RunMeta {
    RunMeta {
        started_at: "2026-11-20T08:20:49Z".parse().unwrap(),
        command: "dr-console".into(),
        dr_version: "0.1.0".into(),
        cache_dir: "./.dr-cache".into(),
        cache_date: "2026-11-20".parse().unwrap(),
        arm: dr_rank::Arm::Curated,
        weights: dr_rank::WeightVector::designed(),
        inputs: inputs.map(str::to_string),
    }
}

/// The schema 2 tables exactly as that version created them, so this test
/// fails if the migration stops matching what is on disk.
const SCHEMA_2: &str = r#"
CREATE TABLE runs (
    id INTEGER PRIMARY KEY, started_at TEXT NOT NULL, finished_at TEXT,
    command TEXT NOT NULL, dr_version TEXT NOT NULL, cache_dir TEXT NOT NULL,
    cache_date TEXT NOT NULL,
    arm TEXT NOT NULL CHECK (arm IN ('curated', 'blinded')), weights TEXT NOT NULL
);
CREATE TABLE case_reports (
    id INTEGER PRIMARY KEY, run_id INTEGER NOT NULL REFERENCES runs(id), entry_id TEXT,
    case_id TEXT NOT NULL, status TEXT NOT NULL CHECK (status IN ('ran', 'failed')),
    error TEXT, disease_gene_symbol TEXT, disease_gene_accession TEXT,
    layer1_targets INTEGER, targets_examined INTEGER, emitted INTEGER, withheld INTEGER,
    report_json TEXT
);
CREATE TABLE candidates (
    id INTEGER PRIMARY KEY, case_report_id INTEGER NOT NULL REFERENCES case_reports(id),
    outcome TEXT NOT NULL CHECK (outcome IN ('emitted', 'withheld')),
    compound_name TEXT NOT NULL, compound_accession TEXT, regulatory_status TEXT NOT NULL,
    target_symbol TEXT NOT NULL, target_accession TEXT NOT NULL, source_engine TEXT NOT NULL,
    slot1 TEXT NOT NULL, slot2 TEXT NOT NULL, slot3 TEXT NOT NULL, slot4 TEXT NOT NULL,
    build_error TEXT
);
CREATE TABLE citations (
    id INTEGER PRIMARY KEY, candidate_id INTEGER NOT NULL REFERENCES candidates(id),
    role TEXT NOT NULL, tier TEXT NOT NULL, pmid INTEGER, citation TEXT NOT NULL
);
CREATE TABLE gene_names (
    accession TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE, is_current INTEGER NOT NULL,
    PRIMARY KEY (accession, name)
);
INSERT INTO runs (started_at, command, dr_version, cache_dir, cache_date, arm, weights)
VALUES ('2026-11-16T05:29:00Z', 'dr layer3 run cases/adss1.yaml', '0.1.0', './.dr-cache',
        '2026-11-16', 'curated', '{}');
INSERT INTO case_reports (run_id, case_id, status, error) VALUES (1, 'adss1', 'failed', 'x');
PRAGMA user_version = 2;
"#;

#[tokio::test]
async fn a_schema_2_store_keeps_its_runs_and_reads_the_new_fields_as_not_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("evidence.sqlite");
    {
        use sqlx::ConnectOptions;
        let mut conn = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .connect()
            .await
            .unwrap();
        sqlx::raw_sql(SCHEMA_2).execute(&mut conn).await.unwrap();
    }
    let store = EvidenceStore::open(&path).await.unwrap();
    let runs = store.runs().await.unwrap();
    assert_eq!(runs.len(), 1, "the schema 2 run survives the migration");
    assert_eq!(runs[0].command, "dr layer3 run cases/adss1.yaml");
    assert_eq!(runs[0].inputs, None);
    assert_eq!(runs[0].traffic, None);
    let cases = store.case_reports(RunId(runs[0].run_id)).await.unwrap();
    assert_eq!(cases.len(), 1);
    assert!(!cases[0].ran);
    assert!(!cases[0].has_layer1);

    // Re-opening a migrated store is a no-op, not a second migration.
    drop(store);
    let again = EvidenceStore::open(&path).await.unwrap();
    assert_eq!(again.runs().await.unwrap().len(), 1);
    let _ = SCHEMA_VERSION;
}

#[tokio::test]
async fn a_run_records_its_inputs_traffic_and_layer1_and_reads_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = EvidenceStore::open(dir.path().join("evidence.sqlite"))
        .await
        .unwrap();
    let run = store
        .begin_run(&meta(Some(r#"{"ema":"data/ema/ema_medicines.xlsx"}"#)))
        .await
        .unwrap();
    let rec = store
        .record_case(run, None, &report("cdkl5_n1"))
        .await
        .unwrap();
    store
        .attach_layer1(
            rec.case_report_id,
            &serde_json::json!({"verdict": "fixture"}),
        )
        .await
        .unwrap();
    let traffic = TrafficRecord {
        cached: 510,
        live: 0,
        absent: 2,
        failed: 0,
    };
    store.record_traffic(run, &traffic).await.unwrap();
    store
        .finish_run(run, "2026-11-20T08:21:07Z".parse().unwrap())
        .await
        .unwrap();

    let row = store.run(run).await.unwrap().expect("the run is there");
    assert_eq!(
        row.inputs.as_deref(),
        Some(r#"{"ema":"data/ema/ema_medicines.xlsx"}"#)
    );
    assert_eq!(row.traffic, Some(traffic));
    assert_eq!(row.cases, 1);
    assert!(store.run(RunId(run.0 + 1)).await.unwrap().is_none());

    let cases = store.case_reports(run).await.unwrap();
    assert_eq!(cases.len(), 1);
    assert!(cases[0].ran);
    assert!(cases[0].has_layer1);
    assert_eq!(cases[0].case_id, "cdkl5_n1");
    let l1 = store
        .layer1_json(rec.case_report_id)
        .await
        .unwrap()
        .unwrap();
    assert!(l1.contains("fixture"));
}
