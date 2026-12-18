//! The console driven headlessly, as a user would click it: no GPU, no
//! network, no real workspace. A temporary workspace holds the CDKL5 case
//! file, an HGNC answer for CDKL5 in the cache under today's date (so the
//! gene lookup is a replay), and an evidence store holding the CDKL5 anchor's
//! real Layer 3 report.

use dr_console::ConsoleApp;
use dr_console::app::View;
use dr_console::config::Config;
use dr_console::wizard::{CaseSource, Choice, EvidenceStep, Step};
use dr_console::workspace::Workspace;
use dr_core::provenance::DbSource;
use dr_layer3::Layer3Report;
use dr_run::{EvidenceArm, InputSpec};
use dr_sources::cache::{Cache, CacheKey};
use dr_sources::hgnc;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture_report() -> Layer3Report {
    let p = repo().join("crates/store/tests/fixtures/cdkl5_n1.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// A workspace with one case, a warm HGNC answer and one recorded run.
fn workspace(with_run: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::new(dir.path());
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
    if with_run {
        std::fs::create_dir_all(ws.console_dir()).unwrap();
        let mut spec = InputSpec::new(dir.path(), ".dr-cache", EvidenceArm::AllHeld);
        spec.set(
            dr_run::library::Role::NonUsApprovals,
            "data/ema/ema_medicines.xlsx",
        );
        dr_console::bg::block_on(async {
            let rec = dr_run::Recording::begin(
                Some(&ws.store_path()),
                &spec,
                "dr layer3 run cases/cdkl5_n1.yaml".into(),
                &dr_rank::WeightVector::designed(),
            )
            .await
            .unwrap();
            rec.case(None, &fixture_report(), None).await.unwrap();
            rec.finish(Default::default()).await.unwrap();
        });
    }
    dir
}

fn app(ws: Option<&Path>) -> ConsoleApp {
    ConsoleApp::with_config(
        Config {
            workspace: ws.map(Path::to_path_buf),
            ..Config::default()
        },
        false,
    )
}

fn harness<'a>(app: ConsoleApp) -> Harness<'a, ConsoleApp> {
    Harness::builder()
        .with_size(egui::vec2(1320.0, 860.0))
        .build_ui_state(|ui, app: &mut ConsoleApp| app.show(ui), app)
}

/// Background work lands on other threads; step until it has.
fn settle(h: &mut Harness<'_, ConsoleApp>) {
    for _ in 0..30 {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    h.run_steps(3);
}

fn next_enabled(h: &Harness<'_, ConsoleApp>, label: &str) -> bool {
    !h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn step_one_will_not_continue_without_a_folder_and_does_with_one() {
    let dir = workspace(false);
    let mut h = harness(app(None));
    settle(&mut h);
    assert!(!next_enabled(&h, "Next"), "no folder chosen");
    h.state_mut().wizard.ws_text = dir.path().join("missing").display().to_string();
    settle(&mut h);
    assert!(!next_enabled(&h, "Next"), "a folder that does not exist");
    h.state_mut().wizard.ws_text = dir.path().display().to_string();
    settle(&mut h);
    assert!(next_enabled(&h, "Next"));
    h.get_by_label("Next").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Case);
    assert_eq!(h.state().config.workspace.as_deref(), Some(dir.path()));

    // A relative path is stored absolute, so a later launch from another
    // folder still finds this workspace.
    let mut h = harness(app(None));
    settle(&mut h);
    h.state_mut().wizard.ws_text = ".".into();
    settle(&mut h);
    h.get_by_label("Next").click();
    settle(&mut h);
    let stored = h.state().config.workspace.clone().unwrap();
    assert!(stored.is_absolute(), "{}", stored.display());
}

#[test]
fn a_saved_case_resolves_its_gene_before_next_and_an_unknown_tissue_blocks() {
    let dir = workspace(false);
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    h.get_by_label("Next").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Case);
    assert!(!next_enabled(&h, "Next"), "no case chosen yet");
    h.state_mut().wizard.case.select_for_test(0);
    settle(&mut h);
    let g = h
        .state()
        .wizard
        .case
        .resolved_gene()
        .expect("CDKL5 resolved from the cache");
    assert_eq!(g.approved_symbol, "CDKL5");
    assert!(g.x_linked);
    assert!(
        next_enabled(&h, "Next"),
        "{:?}",
        h.state().wizard.case.blocks()
    );

    // A typed case naming a tissue the vocabulary does not know is refused,
    // with the tissue named, rather than run with Slot 3 silently unmatched.
    {
        let c = &mut h.state_mut().wizard.case;
        c.source = CaseSource::New;
        c.form.case_id = "probe".into();
        c.form.disease_name = "CDKL5 deficiency disorder".into();
        c.form.gene_symbol = "CDKL5".into();
        c.form.tissues = "Brain_Cortex, not_a_tissue".into();
    }
    settle(&mut h);
    let why = h.state().wizard.case.blocks().unwrap();
    assert!(
        why.contains("consequence"),
        "consequence must be chosen, not defaulted: {why}"
    );
    h.state_mut().wizard.case.form.consequence =
        Some(dr_layer1::MolecularConsequence::DeletionNoTranscript);
    h.state_mut().wizard.case.form.zygosity = Some(dr_layer1::Zygosity::Heterozygous);
    settle(&mut h);
    // A typed gene is looked up when asked, not on every keystroke.
    h.get_by_label("Look up").click();
    settle(&mut h);
    let why = h.state().wizard.case.blocks().unwrap();
    assert!(why.contains("not_a_tissue"), "{why}");
    assert!(!next_enabled(&h, "Next"));
}

#[test]
fn no_built_in_input_needs_a_choice() {
    let dir = workspace(false);
    let ws = Workspace::new(dir.path());
    let mut e = EvidenceStep::default();
    // The paralog screen, EU approvals and the two L1000 files are built
    // in and ask nothing.
    // Reading the literature is on unless turned off (`D-094`); a step
    // with the choice cleared does not run.
    assert_eq!(e.reading, Choice::Use);
    e.reading = Choice::Unset;
    assert!(e.blocks(&ws).unwrap().contains("reads the literature"));
    e.reading = Choice::Use;
    assert!(e.blocks(&ws).unwrap().contains("under Models"));
    // The model on this computer needs no sign-in, only an engine.
    e.reader = Some(dr_sources::reader::ReaderModel::default_reader());
    e.reader_signed_in = false;
    let why = e.blocks(&ws).unwrap();
    assert!(
        why.contains("cannot run here") && why.contains("Linux"),
        "{why}"
    );
    e.reader_signed_in = true;
    assert_eq!(e.blocks(&ws), None, "it reads under the shipped score");
    e.reader_signed_in = false;
    let reader =
        dr_sources::reader::ReaderModel::new(dr_sources::reader::Provider::Codex, "gpt-test");
    e.reader = Some(reader.clone());
    assert!(
        e.blocks(&ws)
            .unwrap()
            .contains("Sign in to ChatGPT (Codex CLI)")
    );
    e.reader_signed_in = true;
    assert_eq!(e.blocks(&ws), None);
    // The one choice lists the papers and reads them (`D-092`).
    let spec = e.spec(&ws);
    assert_eq!(spec.survey.as_ref().unwrap().reader, Some(reader.clone()));
    assert!(spec.extract);
    assert_eq!(spec.reader(), Some(reader.clone()));
    assert_eq!(
        spec.reader_trust, None,
        "no score, so no trust file is named"
    );
    assert!(
        spec.equivalent_command(Path::new("cases/x.yaml"), None)
            .contains("--reader codex:gpt-test")
    );
    // A score taken under another request blocks rather than reading as none.
    let trust = ws.reader_trust_path(&reader);
    std::fs::create_dir_all(trust.parent().unwrap()).unwrap();
    let stale = dr_layer2::extract::ReadingTrustScore {
        reader: reader.clone(),
        fingerprint: "an earlier prompt".into(),
        gold_sha256: dr_layer2::extract::GOLD_SET_SHA256.into(),
        gold_rows: 40,
        attempted: 40,
        proposed: 11,
        agreed: 9,
        agreed_on_alternate: 0,
        false_positives: 0,
        wrong_measurand: 0,
        scored_on: "2026-11-21".parse().unwrap(),
        readings_from: None,
    };
    std::fs::write(&trust, serde_json::to_string(&stale).unwrap()).unwrap();
    assert!(
        e.blocks(&ws).unwrap().contains("Score it again"),
        "{:?}",
        e.blocks(&ws)
    );
    let current = dr_layer2::extract::ReadingTrustScore {
        fingerprint: dr_layer2::extract::reading_fingerprint(&reader).1,
        ..stale
    };
    std::fs::write(&trust, serde_json::to_string(&current).unwrap()).unwrap();
    assert_eq!(e.blocks(&ws), None);
    assert!(
        e.spec(&ws).reader_trust.is_some(),
        "a current score is named"
    );
    e.reading = Choice::Skip;
    assert_eq!(e.blocks(&ws), None);
    assert!(!e.spec(&ws).extract);
    // The register is built in, so the threshold field is always drawn: an
    // out-of-range value blocks and a valid one reaches the run.
    e.threshold = "7".into();
    assert!(e.blocks(&ws).unwrap().contains("transfer threshold"));
    e.threshold = "0.05".into();
    assert_eq!(e.blocks(&ws), None);
    assert_eq!(e.spec(&ws).transfer_threshold, Some(0.05));
    e.threshold.clear();
    // A file that is not there is refused before the run, not during it.
    e.ema.choice = Choice::Use;
    // No path is assumed: used with none given, it asks for one.
    assert!(e.blocks(&ws).unwrap().contains("give its path"));
    e.ema.path = "anywhere/medicines.xlsx".into();
    assert!(e.blocks(&ws).unwrap().contains("EMA register is not at"));
    // The arm defaults to holding every measurement; the blind test is a
    // choice the user makes.
    assert_eq!(EvidenceStep::default().arm, EvidenceArm::AllHeld);
    // A run built from the step names exactly what was chosen.
    e.ema.choice = Choice::Skip;
    let spec = e.spec(&ws);
    assert_eq!(spec.structures, None);
    assert!(
        spec.compares_structures(),
        "every new run compares structures"
    );
    assert_eq!(spec.path_of(dr_run::library::Role::NonUsApprovals), None);
    assert!(!spec.extract, "the console never turns paid extraction on");
}

#[test]
fn a_recorded_run_is_listed_opens_in_the_inspector_and_can_be_run_again() {
    let dir = workspace(true);
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    assert_eq!(h.state().history.len(), 1);
    let row = h.get_by_label_contains("cdkl5_n1");
    row.click();
    settle(&mut h);
    let View::Inspect(insp) = &h.state().view else {
        panic!("clicking a history row opens the inspector");
    };
    let view = insp.view().expect("the stored report reads back");
    assert_eq!(view.report.emitted_candidates.len(), 1);
    if let View::Inspect(i) = &mut h.state_mut().view {
        i.tab = dr_console::inspect::Tab::Candidates;
    }
    settle(&mut h);
    // The fixture records the compound's name as `Allopurinol`.
    assert!(h.query_by_label("Allopurinol on CDKL2").is_some());

    h.get_by_label("Run again with these inputs").click();
    settle(&mut h);
    let w = &h.state().wizard;
    assert_eq!(w.step, Step::Review, "a repeat opens at Review");
    assert_eq!(
        w.evidence.ema.choice,
        Choice::Use,
        "the recorded inputs come back"
    );
    assert_eq!(w.case.case(), Some(fixture_report().case));
}

#[test]
fn export_says_what_the_file_holds_about_the_patient_before_writing_anything() {
    let dir = workspace(true);
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    let id = h.state().history[0].row.run_id;
    h.state_mut().open_run(id);
    settle(&mut h);
    h.get_by_label("Export…").click();
    settle(&mut h);
    assert!(h.query_by_label("Before you export").is_some());
    // It describes the file being written: candidates, no case field, the
    // case id in the name, and a diagnosis the targets imply.
    assert!(
        h.query_by_label_contains("No field of the case is written")
            .is_some()
    );
    assert!(h.query_by_label_contains("implies the diagnosis").is_some());
    assert!(h.query_by_label_contains("cdkl5_n1-run").is_some());
    assert!(h.query_by_label_contains("HPO term(s)").is_none());
}

#[test]
fn a_run_whose_inputs_cannot_load_fails_before_recording_anything() {
    let dir = workspace(false);
    let ws = Workspace::new(dir.path());
    let mut spec = InputSpec::new(dir.path(), ".dr-cache", EvidenceArm::AllHeld);
    spec.set(dr_run::library::Role::Weights, "no-such-weights.json");
    let case =
        dr_layer1::CaseInput::from_yaml_file(ws.shared_cases_dir().join("cdkl5_n1.yaml")).unwrap();
    let mut run = dr_console::runner::RunHandle::start(
        spec,
        case,
        "cases/cdkl5_n1.yaml".into(),
        ws.store_path(),
        egui::Context::default(),
    )
    .unwrap();
    let started = std::time::Instant::now();
    while !run.pump() {
        assert!(started.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(20));
    }
    match run.outcome.take() {
        Some(dr_console::runner::Outcome::Failed(e)) => {
            assert!(e.contains("loading the weights"), "{e}")
        }
        _ => panic!("a bad input path fails the run"),
    }
    // The store is created when a run starts, so that runs started side by
    // side never race to create it; a run that never started records nothing.
    let recorded = dr_console::bg::block_on(async {
        dr_store::EvidenceStore::open_existing(ws.store_path())
            .await
            .unwrap()
            .runs()
            .await
            .unwrap()
    });
    assert!(
        recorded.is_empty(),
        "nothing was recorded for a run that never started"
    );
}

#[test]
fn a_new_case_is_saved_to_the_private_folder_and_never_to_cases() {
    let dir = workspace(false);
    let ws = Workspace::new(dir.path());
    let case = fixture_report().case;
    let p = dr_console::wizard::save_private_case(&ws, &case, None).unwrap();
    assert!(p.starts_with(ws.console_dir()));
    assert!(!p.starts_with(ws.shared_cases_dir()));
    assert_eq!(dr_layer1::CaseInput::from_yaml_file(&p).unwrap(), case);

    // Saving the same case again is fine; a different case under the same id
    // is refused, because the earlier file may be another patient's.
    assert_eq!(
        dr_console::wizard::save_private_case(&ws, &case, None).unwrap(),
        p
    );
    let mut other = case.clone();
    other.age_at_onset = Some("other".into());
    let e = dr_console::wizard::save_private_case(&ws, &other, None).unwrap_err();
    assert!(e.contains("nothing was overwritten"), "{e}");
    assert_eq!(dr_layer1::CaseInput::from_yaml_file(&p).unwrap(), case);
    // The file this session saved itself may be updated.
    dr_console::wizard::save_private_case(&ws, &other, Some(&p)).unwrap();
    assert_eq!(dr_layer1::CaseInput::from_yaml_file(&p).unwrap(), other);
}
