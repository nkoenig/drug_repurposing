//! Shared set-up for the console's headless tests: a temporary workspace
//! with the CDKL5 case, a warm HGNC answer, and recorded runs built from
//! reports captured from real runs.
#![allow(dead_code)]

use dr_console::ConsoleApp;
use dr_console::config::Config;
use dr_core::provenance::DbSource;
use dr_layer3::Layer3Report;
use dr_run::{InputSpec, Recording};
use dr_sources::cache::{Cache, CacheKey};
use dr_sources::hgnc;
use dr_sources::http::TrafficCounts;
use dr_store::{EvidenceStore, RunMeta};
use egui_kittest::Harness;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn json<T: serde::de::DeserializeOwned>(path: PathBuf) -> T {
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The CDKL5 anchor, curated: emits allopurinol for CDKL2.
pub fn curated() -> Layer3Report {
    json(repo().join("crates/store/tests/fixtures/cdkl5_n1.json"))
}

/// The ADSS1 anchor, curated.
pub fn adss1() -> Layer3Report {
    json(repo().join("crates/store/tests/fixtures/adss1.json"))
}

/// The CDKL5 anchor's blind test, captured 2026-11-20 from a console run
/// with the EMA register and the paralog screen: abstains, all withheld.
pub fn blind() -> Layer3Report {
    json(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cdkl5_n1_blind_layer3.json"))
}

/// The curated CDKL5 run's Layer 1 report, captured the same day.
pub fn layer1() -> serde_json::Value {
    json(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cdkl5_n1_layer1.json"))
}

pub fn spec(root: &Path) -> InputSpec {
    let mut s = InputSpec::new(root, ".dr-cache");
    s.set(
        dr_run::library::Role::NonUsApprovals,
        "data/ema/ema_medicines.xlsx",
    );
    s.set(
        dr_run::library::Role::ParalogScreen,
        "data/benchmark/flister2024/h1299_paralog_gi.tsv",
    );
    s
}

pub fn traffic(cached: u64, failed: u64) -> TrafficCounts {
    TrafficCounts {
        cache_hits: cached,
        failures: failed,
        ..TrafficCounts::default()
    }
}

/// Run ids recorded by [`seeded`], in order.
pub struct Runs {
    pub curated: i64,
    pub blind: i64,
    pub bench: i64,
    pub unrecorded_inputs: i64,
    pub stopped: i64,
}

/// A workspace with the case file, a warm HGNC answer, and five runs: a
/// curated run with its Layer 1 report, its blind test, a two-case run with
/// one failed case, a run written without inputs or counts (as schema 2
/// wrote), and a run that stopped part-way.
pub fn seeded() -> (tempfile::TempDir, Runs) {
    let dir = workspace();
    let root = dir.path().to_path_buf();
    let ws = dr_console::workspace::Workspace::new(&root);
    std::fs::create_dir_all(ws.console_dir()).unwrap();
    let store_path = ws.store_path();
    let runs = dr_console::bg::block_on(async {
        let w = dr_rank::WeightVector::designed();
        let cmd = |a: &str| format!("dr layer3 run cases/cdkl5_n1.yaml{a}");

        // Recorded through the store rather than through `Recording`, because
        // no run records the curated arm any more (`D-099`). A store written
        // before then holds runs like this one, and the history and the
        // comparison still have to read them.
        let store = EvidenceStore::open(&store_path).await.unwrap();
        let curated_run = store
            .begin_run(&RunMeta {
                started_at: chrono::Utc::now(),
                command: cmd(""),
                dr_version: dr_run::VERSION.to_string(),
                cache_dir: "./.dr-cache".into(),
                cache_date: chrono::Utc::now().date_naive(),
                arm: dr_rank::Arm::Curated,
                weights: w.clone(),
                inputs: Some(spec(&root).to_json()),
            })
            .await
            .unwrap();
        let rec = store
            .record_case(curated_run, None, &curated())
            .await
            .unwrap();
        store
            .attach_layer1(rec.case_report_id, &layer1())
            .await
            .unwrap();
        store
            .record_traffic(
                curated_run,
                &dr_store::TrafficRecord {
                    cached: 477,
                    live: 0,
                    absent: 0,
                    failed: 0,
                },
            )
            .await
            .unwrap();
        store
            .finish_run(curated_run, chrono::Utc::now())
            .await
            .unwrap();
        let curated_id = curated_run.0;

        let r = Recording::begin(Some(&store_path), &spec(&root), cmd(""), &w)
            .await
            .unwrap();
        r.case(None, &blind(), None).await.unwrap();
        r.finish(traffic(475, 0)).await.unwrap();
        let blind_id = r.run_id().unwrap().0;

        let r = Recording::begin(
            Some(&store_path),
            &spec(&root),
            "dr bench run --live".into(),
            &w,
        )
        .await
        .unwrap();
        r.failure(
            Some("BM-003"),
            "cases/missing.yaml",
            "loading case: no such file",
        )
        .await
        .unwrap();
        r.case(Some("BM-002"), &curated(), None).await.unwrap();
        r.case(Some("BM-001"), &adss1(), None).await.unwrap();
        r.finish(traffic(900, 2)).await.unwrap();
        let bench_id = r.run_id().unwrap().0;

        let meta = RunMeta {
            started_at: "2026-11-16T05:29:00Z".parse().unwrap(),
            command: "dr layer3 run cases/cdkl5_n1.yaml".into(),
            dr_version: "0.1.0".into(),
            cache_dir: "./.dr-cache".into(),
            cache_date: "2026-11-16".parse().unwrap(),
            arm: dr_rank::Arm::Curated,
            weights: w.clone(),
            inputs: None,
        };
        let old = store.begin_run(&meta).await.unwrap();
        store.record_case(old, None, &curated()).await.unwrap();
        store
            .finish_run(old, "2026-11-16T05:30:00Z".parse().unwrap())
            .await
            .unwrap();

        let stopped = store
            .begin_run(&RunMeta {
                inputs: Some("{}".into()),
                ..meta
            })
            .await
            .unwrap();

        Runs {
            curated: curated_id,
            blind: blind_id,
            bench: bench_id,
            unrecorded_inputs: old.0,
            stopped: stopped.0,
        }
    });
    (dir, runs)
}

/// A workspace with the case file and a warm HGNC answer, and no store.
pub fn workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let ws = dr_console::workspace::Workspace::new(dir.path());
    std::fs::create_dir_all(ws.shared_cases_dir()).unwrap();
    std::fs::copy(
        repo().join("cases/cdkl5_n1.yaml"),
        ws.shared_cases_dir().join("cdkl5_n1.yaml"),
    )
    .unwrap();
    let body = std::fs::read_to_string(
        repo().join("crates/layer1/tests/fixtures/cdkl5/hgnc_symbol_CDKL5.json"),
    )
    .unwrap();
    Cache::new(ws.cache_dir())
        .put(
            &CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_symbol("CDKL5")),
            &body,
        )
        .unwrap();
    dir
}

pub fn app(ws: Option<&Path>) -> ConsoleApp {
    ConsoleApp::with_config(
        Config {
            workspace: ws.map(Path::to_path_buf),
            ..Config::default()
        },
        false,
    )
}

pub fn harness<'a>(app: ConsoleApp) -> Harness<'a, ConsoleApp> {
    Harness::builder()
        .with_size(egui::vec2(1320.0, 2000.0))
        .build_ui_state(|ui, app: &mut ConsoleApp| app.show(ui), app)
}

/// Background work lands on other threads; step until it has.
pub fn settle(h: &mut Harness<'_, ConsoleApp>) {
    for _ in 0..25 {
        h.step();
        std::thread::sleep(Duration::from_millis(15));
    }
    h.run_steps(3);
}
