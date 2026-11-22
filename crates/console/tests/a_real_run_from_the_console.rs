//! One real run through the console's own runner, recorder and history,
//! against a real workspace. `#[ignore]`d because it needs the cache and the
//! data files, which are not committed; run it with
//!
//! ```text
//! DR_CONSOLE_LIVE_WORKSPACE=/path/to/workspace \
//!   cargo test -p dr-console --test a_real_run_from_the_console -- --ignored --nocapture
//! ```
//!
//! The workspace must hold `.dr-cache`, `cases/cdkl5_n1.yaml` and the data
//! files under `data/`. On a warm cache date the run replays almost entirely.

use dr_console::history;
use dr_console::inspect::Inspector;
use dr_console::runner::{Outcome, RunHandle};
use dr_console::workspace::Workspace;
use dr_run::{EvidenceArm, InputSpec};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[test]
#[ignore = "needs a real workspace with a cache; set DR_CONSOLE_LIVE_WORKSPACE"]
fn a_curated_cdkl5_run_emits_allopurinol_is_recorded_and_reads_back() {
    let Some(root) = std::env::var_os("DR_CONSOLE_LIVE_WORKSPACE") else {
        panic!("set DR_CONSOLE_LIVE_WORKSPACE");
    };
    let ws = Workspace::new(PathBuf::from(root));
    let mut spec = InputSpec::new(ws.root.clone(), ".dr-cache", EvidenceArm::AllHeld);
    spec.set(
        dr_run::library::Role::NonUsApprovals,
        "data/ema/ema_medicines.xlsx",
    );
    spec.set(
        dr_run::library::Role::ParalogScreen,
        "data/benchmark/flister2024/h1299_paralog_gi.tsv",
    );
    if dr_sources::foldseek::is_available() {
        spec.structures = Some(".dr-console/structures".into());
    }
    let case_file = PathBuf::from("cases/cdkl5_n1.yaml");
    let case = dr_layer1::CaseInput::from_yaml_file(ws.root.join(&case_file)).unwrap();

    let started = Instant::now();
    let mut run = RunHandle::start(
        spec,
        case,
        case_file,
        ws.store_path(),
        egui::Context::default(),
    )
    .unwrap();
    while !run.pump() {
        assert!(
            started.elapsed() < Duration::from_secs(1200),
            "the run did not end"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    let t = run.traffic();
    println!(
        "ran in {:.0}s: {} cached, {} live, {} absent, {} failed",
        started.elapsed().as_secs_f32(),
        t.cache_hits,
        t.live_fetches,
        t.absent,
        t.failures
    );
    for n in &run.notes {
        println!("note: {n}");
    }
    let finished = match run.outcome.take() {
        Some(Outcome::Finished(f)) => f,
        Some(Outcome::Failed(e)) => panic!("the run failed: {e}"),
        other => panic!("unexpected end: {}", other.is_some()),
    };
    let l3 = &finished.run.layer3;
    let emitted: Vec<String> = l3
        .emitted_candidates
        .iter()
        .map(|c| {
            format!(
                "{} -> {}",
                c.candidate.compound().name(),
                c.candidate.target().symbol()
            )
        })
        .collect();
    println!("emitted: {emitted:?}");
    assert!(
        emitted
            .iter()
            .any(|e| e.to_uppercase().starts_with("ALLOPURINOL -> CDKL2")),
        "the curated arm emits allopurinol for CDKL2: {emitted:?}"
    );

    // The run is in the store with its inputs, its traffic and its Layer 1
    // report, exactly as the history panel and the inspector will read it.
    let run_id = finished.run_id.expect("recorded");
    let runs = dr_console::bg::block_on(history::load(&ws.store_path())).unwrap();
    let row = runs
        .iter()
        .find(|r| r.row.run_id == run_id)
        .expect("in the history");
    assert!(matches!(row.inputs, history::Inputs::Recorded(_)));
    assert!(row.row.traffic.is_some());
    assert_eq!(row.title(), "cdkl5_n1");
    println!(
        "history row: {} · {} · {}",
        row.title(),
        row.arm_label(),
        row.verdict().label()
    );
    let insp = Inspector::open(row.clone(), &ws.store_path());
    let view = insp.view().expect("the stored report reads back");
    assert!(view.layer1.is_some(), "the Layer 1 report is attached");
    assert_eq!(
        view.report.emitted_candidates.len(),
        l3.emitted_candidates.len()
    );
}

/// The blind test of the same case, then the comparison between the two: on
/// one warm cache date it must be a clean comparison that differs only by arm.
#[test]
#[ignore = "needs a real workspace with a cache; set DR_CONSOLE_LIVE_WORKSPACE"]
fn a_blind_test_abstains_with_a_proposed_screen_and_compares_cleanly_with_the_curated_run() {
    let Some(root) = std::env::var_os("DR_CONSOLE_LIVE_WORKSPACE") else {
        panic!("set DR_CONSOLE_LIVE_WORKSPACE");
    };
    let ws = Workspace::new(PathBuf::from(root));
    let mut spec = InputSpec::new(ws.root.clone(), ".dr-cache", EvidenceArm::BlindTest);
    spec.set(
        dr_run::library::Role::NonUsApprovals,
        "data/ema/ema_medicines.xlsx",
    );
    spec.set(
        dr_run::library::Role::ParalogScreen,
        "data/benchmark/flister2024/h1299_paralog_gi.tsv",
    );
    if dr_sources::foldseek::is_available() {
        spec.structures = Some(".dr-console/structures".into());
    }
    let case_file = PathBuf::from("cases/cdkl5_n1.yaml");
    let case = dr_layer1::CaseInput::from_yaml_file(ws.root.join(&case_file)).unwrap();
    let started = Instant::now();
    let mut run = RunHandle::start(
        spec,
        case,
        case_file,
        ws.store_path(),
        egui::Context::default(),
    )
    .unwrap();
    while !run.pump() {
        assert!(started.elapsed() < Duration::from_secs(1200));
        std::thread::sleep(Duration::from_millis(200));
    }
    let t = run.traffic();
    println!(
        "blind run: {} cached, {} live, {} failed",
        t.cache_hits, t.live_fetches, t.failures
    );
    let Some(Outcome::Finished(f)) = run.outcome.take() else {
        panic!("the blind run did not finish");
    };
    assert!(
        f.run.layer3.emitted_candidates.is_empty(),
        "the blind arm emits nothing"
    );
    assert!(
        !f.run.layer3.proposed_screens.is_empty(),
        "and proposes the experiment instead"
    );

    let runs = dr_console::bg::block_on(history::load(&ws.store_path())).unwrap();
    let blind = runs
        .iter()
        .find(|r| Some(r.row.run_id) == f.run_id)
        .unwrap()
        .clone();
    let curated = runs
        .iter()
        .find(|r| {
            r.row.run_id < blind.row.run_id && r.row.arm == "curated" && r.title() == "cdkl5_n1"
        })
        .expect("run the curated test first")
        .clone();
    let cmp = dr_console::compare::Comparison::open(curated, blind, &ws.store_path());
    for c in &cmp.checks {
        println!("check: {} · {:?} · {}", c.what, c.tone, c.detail);
    }
    assert!(
        dr_console::compare::is_clean(&cmp.checks),
        "one cache date, both finished, nothing failed"
    );
    let diffs = cmp.cases.as_ref().unwrap();
    assert_eq!(diffs.len(), 1);
    println!("diff: {:?}", diffs[0]);
    assert_eq!(diffs[0].emitted, (1, 0));
}
