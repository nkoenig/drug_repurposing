//! Every screen of the console, drawn headlessly from recorded runs: the
//! inspector's tabs, an abstention with its slot tally, a multi-case run
//! with a failed case, the history's verdicts, the comparison and its
//! preconditions, and the wizard's review, run and results steps.

mod common;

use common::{Runs, app, harness, seeded, settle};
use dr_console::app::View;
use dr_console::history;
use dr_console::inspect::{CaseView, Tab};
use dr_console::wizard::{CaseSource, Choice, Step};
use egui_kittest::kittest::Queryable;

fn open(h: &mut egui_kittest::Harness<'_, dr_console::ConsoleApp>, id: i64) {
    h.state_mut().open_run(id);
    settle(h);
}

fn tab(h: &mut egui_kittest::Harness<'_, dr_console::ConsoleApp>, t: Tab) {
    if let View::Inspect(i) = &mut h.state_mut().view {
        i.tab = t;
    }
    settle(h);
}

fn has(h: &egui_kittest::Harness<'_, dr_console::ConsoleApp>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn an_emitting_run_draws_every_tab() {
    let (dir, Runs { curated, .. }) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    open(&mut h, curated);
    assert!(has(&h, "1 candidate(s) emitted"));
    assert!(has(&h, "Hazard keywords"));

    tab(&mut h, Tab::Candidates);
    assert!(has(&h, "Allopurinol on CDKL2"));
    assert!(has(&h, "WITHHELD"));
    h.get_by_label("Approved drugs only").click();
    settle(&mut h);
    h.query_all_by_label_contains("details")
        .next()
        .unwrap()
        .click();
    settle(&mut h);
    assert!(has(&h, "Evidence note"));

    tab(&mut h, Tab::Layer1);
    assert!(has(&h, "TOP RANK"));
    assert!(
        has(&h, "CONTESTED BY CDKL1"),
        "the anchor's documented verdict"
    );
    assert!(has(&h, "[0.588, 0.688]"));

    tab(&mut h, Tab::Experiments);
    assert!(has(&h, "Screen for CDKL"));
    assert!(has(&h, "A result fills"));

    tab(&mut h, Tab::Inputs);
    assert!(has(&h, "OPTIONAL INPUTS"));
    assert!(has(&h, "data/ema/ema_medicines.xlsx"));
    assert!(has(&h, "477 cached"));
    h.get_by_label("Copy").click();
    settle(&mut h);
    assert!(has(&h, "Copied"));

    tab(&mut h, Tab::Raw);
    assert!(h.state().view_is_inspect());
}

#[test]
fn a_blind_run_reads_as_an_abstention_with_what_blocked_it() {
    let (dir, Runs { blind, .. }) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    open(&mut h, blind);
    assert!(has(&h, "Abstained: every candidate was withheld"));
    assert!(
        has(&h, "distinct drug(s)"),
        "records and drugs are both named"
    );
    assert!(has(&h, "Unfilled"));
    assert!(has(&h, "the result is the experiment that would decide it"));
    tab(&mut h, Tab::Layer1);
    assert!(
        has(&h, "was not recorded"),
        "a run without a Layer 1 report says so"
    );
    tab(&mut h, Tab::Experiments);
    assert!(has(&h, "SHORTLIST"));
    assert!(has(&h, "not a rank and not a recommendation"));
}

#[test]
fn a_multi_case_run_names_its_failed_case_and_offers_the_others() {
    let (dir, Runs { bench, .. }) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    open(&mut h, bench);
    assert!(has(&h, "This case failed and produced no report"));
    assert!(has(&h, "loading case: no such file"));
    // The repeat button is refused for a run of several cases, with a reason.
    let View::Inspect(i) = &h.state().view else {
        panic!()
    };
    assert_eq!(i.run.cases.len(), 3);
    assert_eq!(i.run.title(), "3 cases");
    let store = dr_console::workspace::Workspace::new(dir.path()).store_path();
    if let View::Inspect(i) = &mut h.state_mut().view {
        i.select_case(2, &store);
    }
    settle(&mut h);
    let View::Inspect(i) = &h.state().view else {
        panic!()
    };
    assert_eq!(i.case_index, 2);
    assert!(i.view().is_some(), "the ADSS1 case reads back");
}

#[test]
fn the_history_shows_each_run_with_the_verdict_that_matters_most() {
    let (dir, runs) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    let v = |id: i64| {
        h.state()
            .history
            .iter()
            .find(|r| r.row.run_id == id)
            .unwrap()
            .verdict()
    };
    assert_eq!(v(runs.curated), history::Verdict::Emitted { candidates: 1 });
    assert_eq!(v(runs.blind), history::Verdict::Abstained);
    assert_eq!(
        v(runs.bench),
        history::Verdict::ShortOfData { ran: 2, of: 3 }
    );
    assert_eq!(v(runs.stopped), history::Verdict::Unfinished);
    assert!(has(&h, "UNFINISHED"));
    assert!(has(&h, "SHORT OF DATA"));
    assert!(has(&h, "HAND-ENTERED ANSWERS HELD"));
    // The filter reads the arm too, and the arm worth finding is the one a
    // run can no longer have (`D-099`).
    h.state_mut().filter = "hand-entered".into();
    settle(&mut h);
    let shown: Vec<_> = h
        .state()
        .history
        .iter()
        .filter(|r| r.matches("hand-entered"))
        .map(|r| r.row.run_id)
        .collect();
    assert!(shown.contains(&runs.curated), "{shown:?}");
    assert!(
        !shown.contains(&runs.blind) && !shown.contains(&runs.bench),
        "a run that held nothing by hand is not found by that filter: {shown:?}"
    );
    h.state_mut().filter = "nothing-matches-this".into();
    settle(&mut h);
    assert!(has(&h, "No run matches that filter"));

    // An older run reads its inputs as not recorded, never as "none".
    open(&mut h, runs.unrecorded_inputs);
    tab(&mut h, Tab::Inputs);
    assert!(has(&h, "Not recorded"));
    assert!(has(&h, "Requests"));
}

#[test]
fn a_comparison_says_whether_it_is_clean_before_what_differs() {
    let (dir, runs) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    h.state_mut().compare_runs(runs.curated, runs.blind);
    settle(&mut h);
    assert!(has(&h, "Yes, as far as the store can tell"));
    assert!(has(&h, "DIFFERENT EVIDENCE ARMS"));
    assert!(has(&h, "ONLY IN A"));

    assert!(has(&h, "SAME OPTIONAL INPUTS"));

    // Runs given different inputs are not a clean comparison of anything,
    // whatever else matches: the difference could be the inputs.
    let a = h
        .state()
        .history
        .iter()
        .find(|r| r.row.run_id == runs.curated)
        .unwrap()
        .clone();
    let mut b = h
        .state()
        .history
        .iter()
        .find(|r| r.row.run_id == runs.blind)
        .unwrap()
        .clone();
    if let history::Inputs::Recorded(s) = &mut b.inputs {
        s.structure_comparison = !s.structure_comparison;
    }
    let checks = dr_console::compare::preconditions(&a, &b);
    assert!(!dr_console::compare::is_clean(&checks));
    assert!(
        checks
            .iter()
            .any(|c| c.detail.starts_with("protein structures differ"))
    );

    h.state_mut()
        .compare_runs(runs.unrecorded_inputs, runs.stopped);
    settle(&mut h);
    assert!(has(&h, "No: read the differences below"));
    assert!(has(&h, "NOT BOTH FINISHED"));
    assert!(has(&h, "REQUEST COUNTS NOT RECORDED"));
    assert!(has(&h, "INPUTS NOT RECORDED"));
    assert!(has(&h, "share no case"));

    h.state_mut().compare_runs(runs.curated, runs.bench);
    settle(&mut h);
    assert!(has(&h, "REQUESTS FAILED"));
    assert!(has(&h, "DIFFERENT CASES"));
}

#[test]
fn the_wizard_reviews_runs_and_shows_results_and_a_failed_run_says_why() {
    let (dir, runs) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    open(&mut h, runs.curated);
    h.get_by_label("Run again with these inputs").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Review);
    assert!(!has(&h, "EQUIVALENT COMMAND"));
    assert!(has(&h, "the designed vector"));
    assert!(has(&h, "UTC, which is what the cache keys on"));
    // The console says what the command line says on stderr: no run holds this
    // project's own measurements (`D-099`, `D-080`). Said here even though the
    // run being repeated did hold them, because what matters is what *this*
    // run will do.
    assert!(
        has(&h, "hand-entered measurements are never"),
        "the review step says the measurements are not used"
    );

    // Back through the steps the stepper allows.
    h.get_by_label("Back").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Evidence);
    {
        let e = &mut h.state_mut().wizard.evidence;
        e.cells.choice = Choice::Use;
        e.cells.path = "data/l1000/cellinfo.txt".into();
        e.threshold = "0.6".into();
        e.weights.choice = Choice::Use;
    }
    settle(&mut h);
    assert!(has(&h, "Transfer threshold"));
    // The recorded paralog screen is not in this temporary workspace, and a
    // missing file is refused here rather than during the run.
    assert!(has(&h, "is not at"));
    {
        let e = &mut h.state_mut().wizard.evidence;
        e.redundancy.choice = Choice::Skip;
        e.ema.choice = Choice::Skip;
        e.weights.choice = Choice::Skip;
        e.threshold = "7".into();
    }
    let cells = dir.path().join("data/l1000/cellinfo.txt");
    std::fs::create_dir_all(cells.parent().unwrap()).unwrap();
    std::fs::write(&cells, "").unwrap();
    settle(&mut h);
    assert!(has(&h, "greater than 0 and at most 1"));

    // A run whose inputs cannot load fails, and the run step says why.
    let ws = dr_console::workspace::Workspace::new(dir.path());
    let mut bad = dr_run::InputSpec::new(dir.path(), ".dr-cache");
    bad.set(dr_run::library::Role::Weights, "missing-weights.json");
    let handle = dr_console::runner::RunHandle::start(
        bad,
        common::curated().case,
        "cases/cdkl5_n1.yaml".into(),
        ws.store_path(),
        h.ctx.clone(),
    )
    .unwrap();
    h.state_mut().wizard.track(handle, "cdkl5_n1".into());
    settle(&mut h);
    assert!(has(&h, "loading the weights"));
    assert!(has(&h, "Back to review"));

    // Results, for a run that abstained: the experiment is shown with it.
    h.state_mut().wizard.result = Some((Some(runs.blind), CaseView::new(common::blind(), None)));
    h.state_mut().wizard.step = Step::Results;
    settle(&mut h);
    assert!(has(&h, "Recorded as run"));
    assert!(has(&h, "Proposed experiment"));
    h.get_by_label("Compare with this case's previous run")
        .click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Compare(_)));
    h.get_by_label_contains("New run").click();
    settle(&mut h);
    assert_eq!(
        h.state().wizard.step,
        Step::Case,
        "a fresh run in the same workspace"
    );
}

#[test]
fn a_typed_case_draws_its_form_masked_until_revealed() {
    let dir = common::workspace();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    h.get_by_label("Next").click();
    settle(&mut h);
    h.get_by_label("New case").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.case.source, CaseSource::New);
    assert!(has(&h, "Case id"));
    {
        let f = &mut h.state_mut().wizard.case.form;
        f.case_id = "probe_case".into();
        f.disease_name = "CDKL5 deficiency disorder".into();
        f.gene_symbol = "CDKL5".into();
        f.consequence = Some(dr_layer1::MolecularConsequence::DeletionNoTranscript);
        f.zygosity = Some(dr_layer1::Zygosity::Heterozygous);
        f.hpo = "HP:0001250".into();
        f.tissues = "Brain_Cortex".into();
    }
    settle(&mut h);
    assert!(has(&h, "1 term(s)"), "masked: a count, not the terms");
    h.get_by_label("Show on screen").click();
    settle(&mut h);
    assert!(has(&h, "HP:0001250"));
    h.get_by_label("Look up").click();
    settle(&mut h);
    h.get_by_label("Next").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Evidence);
    let saved = dr_console::workspace::Workspace::new(dir.path())
        .private_cases_dir()
        .join("probe_case.yaml");
    assert!(
        saved.is_file(),
        "the typed case was saved privately before going on"
    );
}

#[test]
fn the_chrome_toggles_theme_and_dismisses_notices() {
    let (dir, runs) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    h.get_by_label("Light theme").click();
    settle(&mut h);
    assert_eq!(
        h.state().config.theme,
        Some(dr_console::config::ThemeChoice::Light)
    );
    h.get_by_label("Dark theme").click();
    settle(&mut h);
    assert_eq!(
        h.state().config.theme,
        Some(dr_console::config::ThemeChoice::Dark)
    );

    // Asking for a previous run that does not exist is a notice, not a crash.
    // The earliest run of this case has nothing before it to compare with.
    let first = runs.curated.min(runs.unrecorded_inputs);
    h.state_mut().wizard.result = Some((Some(first), CaseView::new(common::curated(), None)));
    h.state_mut().wizard.step = Step::Results;
    settle(&mut h);
    h.get_by_label("Compare with this case's previous run")
        .click();
    settle(&mut h);
    assert!(has(&h, "no earlier run of cdkl5_n1"));
    h.get_by_label("Dismiss").click();
    settle(&mut h);
    assert!(!has(&h, "no earlier run of cdkl5_n1"));

    open(&mut h, runs.curated);
    h.get_by_label("Export…").click();
    settle(&mut h);
    h.get_by_label("Close").click();
    settle(&mut h);
    assert!(!has(&h, "Before you export"));
}

#[test]
fn the_icon_is_square_opaque_inside_and_clear_at_the_corners() {
    let icon = dr_console::icon::window_icon();
    assert_eq!((icon.width, icon.height), (256, 256));
    assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    assert_eq!(icon.rgba[3], 0, "the rounded corner is transparent");
    let centre = ((128 * 256 + 128) * 4) as usize;
    assert_eq!(icon.rgba[centre + 3], 255);
}

#[test]
fn day_headings_name_today_and_yesterday() {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 20).unwrap();
    assert!(history::day_heading(Some(today), today).starts_with("Today"));
    assert!(history::day_heading(today.pred_opt(), today).starts_with("Yesterday"));
    assert_eq!(
        history::day_heading(chrono::NaiveDate::from_ymd_opt(2026, 11, 16), today),
        "Mon 16 Nov 2026"
    );
    assert_eq!(history::day_heading(None, today), "date not readable");
    assert!(history::utc_day("2026-11-20T08:20:49Z").is_some());
    assert_eq!(history::arm_label("something-else"), "arm not recorded");
    let t = dr_console::config::ThemeChoice::Dark;
    assert_eq!(t.toggled().toggled(), t);
    assert_eq!(t.egui(), egui::Theme::Dark);
}

/// The Layer 1 tab's other two verdicts, drawn from the captured report with
/// its candidate list cut to one (a decided first place) and replaced by an
/// abstention. Shapes for drawing, not findings.
#[test]
fn the_layer1_tab_draws_a_decided_rank_and_an_abstention() {
    let (dir, runs) = seeded();
    let ws = dr_console::workspace::Workspace::new(dir.path());
    let mut decided = common::layer1();
    let cands = decided["verdict"]["candidates"].as_array_mut().unwrap();
    cands.truncate(1);
    let mut abstained = common::layer1();
    abstained["verdict"] = serde_json::json!({
        "verdict": "abstained",
        "reason": "fixture: the variant gate blocked every route",
        "dropped": [],
        "would_change_this": ["a functional allele in affected cells"]
    });
    let ids = dr_console::bg::block_on(async {
        let store = dr_store::EvidenceStore::open(ws.store_path())
            .await
            .unwrap();
        let cases = store
            .case_reports(dr_store::RunId(runs.bench))
            .await
            .unwrap();
        let ran: Vec<i64> = cases
            .iter()
            .filter(|c| c.ran)
            .map(|c| c.case_report_id)
            .collect();
        store.attach_layer1(ran[0], &decided).await.unwrap();
        store.attach_layer1(ran[1], &abstained).await.unwrap();
        ran
    });
    assert_eq!(ids.len(), 2);
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    open(&mut h, runs.bench);
    for (index, expect) in [(1, "DECIDED"), (2, "Layer 1 abstained")] {
        if let View::Inspect(i) = &mut h.state_mut().view {
            i.select_case(index, &ws.store_path());
            i.tab = Tab::Layer1;
        }
        settle(&mut h);
        assert!(has(&h, expect), "{expect}");
    }
    assert!(has(&h, "a functional allele in affected cells"));
}

#[test]
fn a_workspace_without_cases_or_a_readable_store_says_so() {
    // No cases folder: the case step says to enter one instead.
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    assert!(has(&h, "No runs recorded yet"));
    h.get_by_label("Next").click();
    settle(&mut h);
    assert!(has(&h, "No case files"));
    // The stepper reopens an earlier step.
    h.get_by_label_contains("Workspace").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Workspace);

    // A store this build cannot read is an error in the panel, not an empty
    // history.
    let ws = dr_console::workspace::Workspace::new(dir.path());
    std::fs::create_dir_all(ws.console_dir()).unwrap();
    std::fs::write(ws.store_path(), b"this is not a sqlite file").unwrap();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    assert!(has(&h, "could not be read"));

    // No workspace chosen at all.
    let mut h = harness(app(None));
    settle(&mut h);
    assert!(has(&h, "Choose a workspace to see its past runs"));
}

#[test]
fn repeating_a_run_whose_case_file_is_gone_saves_the_case_privately() {
    let (dir, runs) = seeded();
    let ws = dr_console::workspace::Workspace::new(dir.path());
    std::fs::remove_file(ws.shared_cases_dir().join("cdkl5_n1.yaml")).unwrap();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    open(&mut h, runs.curated);
    h.get_by_label("Run again with these inputs").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Review);
    assert!(ws.private_cases_dir().join("cdkl5_n1.yaml").is_file());
    assert!(!ws.shared_cases_dir().join("cdkl5_n1.yaml").exists());
}

/// Runs go side by side: a second run can be set up and started while one
/// is going, neither replaces the other, and each is read when it ends
/// whatever is on screen.
#[test]
fn a_second_run_starts_while_one_is_going_and_each_is_read_when_it_ends() {
    let (dir, runs) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    let (first, first_tx) = dr_console::runner::RunHandle::driven_for_test();
    h.state_mut().wizard.track(first, "cdkl5_n1".into());
    settle(&mut h);
    assert!(
        has(&h, "Running cdkl5_n1 ·"),
        "the history panel shows the run in progress"
    );

    // Set up another from a past run while the first goes on.
    open(&mut h, runs.curated);
    h.get_by_label("Run again with these inputs").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Review);
    {
        // The recorded inputs are not in this temporary workspace, and a
        // missing one blocks Run; without them nothing does.
        let e = &mut h.state_mut().wizard.evidence;
        for row in [&mut e.redundancy, &mut e.ema, &mut e.cells, &mut e.weights] {
            row.choice = Choice::Skip;
        }
    }
    settle(&mut h);
    assert!(has(
        &h,
        "One run is already going; this one runs beside it."
    ));
    assert!(h.state().wizard.is_running(), "the first run was kept");

    let (second, second_tx) = dr_console::runner::RunHandle::driven_for_test();
    let second_id = h.state_mut().wizard.track(second, "adss1".into());
    settle(&mut h);
    assert_eq!(h.state().wizard.running().count(), 2);
    assert!(has(&h, "Running cdkl5_n1 ·") && has(&h, "Running adss1 ·"));

    // The first ends while a past run is on screen: it is read, and since it
    // was not the run on screen, a notice says how it ended.
    open(&mut h, runs.curated);
    first_tx
        .send(dr_console::runner::RunEvent::Failed(
            "fixture failure".into(),
        ))
        .unwrap();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Inspect(_)));
    assert!(has(&h, "The run of cdkl5_n1 failed: fixture failure"));
    assert_eq!(h.state().wizard.running().count(), 1);

    // New run gives the screen to a fresh setup and leaves the second going;
    // its row brings it back.
    h.state_mut().wizard.watch(second_id);
    h.state_mut().view = View::Wizard;
    settle(&mut h);
    h.get_by_label_contains("New run").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Case);
    assert!(h.state().wizard.is_running());
    h.get_by_label_contains("Running adss1 ·").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Run);
    assert_eq!(h.state().wizard.watching, Some(second_id));

    // Ending while on screen, it is reported on the Run step itself.
    second_tx
        .send(dr_console::runner::RunEvent::Cancelled)
        .unwrap();
    settle(&mut h);
    assert!(!h.state().wizard.is_running());
    assert!(
        h.state()
            .wizard
            .watched()
            .and_then(|r| r.error.as_deref())
            .is_some_and(|e| e.starts_with("Cancelled"))
    );
    assert!(has(&h, "Back to review"));
}

#[test]
fn the_raw_report_masks_patient_fields_until_asked() {
    let (dir, runs) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    open(&mut h, runs.curated);
    tab(&mut h, Tab::Raw);
    let masked =
        dr_console::inspect::masked_case(&serde_json::to_value(common::curated()).unwrap());
    let case = &masked["case"];
    assert_eq!(case["sex"], "•••");
    assert!(
        case["phenotypes_hpo"]
            .as_str()
            .unwrap()
            .starts_with("••• (")
    );
    assert_eq!(
        case["gene_symbol"], "CDKL5",
        "the diagnosis is not a patient field"
    );
    h.get_by_label("Show patient details").click();
    settle(&mut h);
    let View::Inspect(i) = &h.state().view else {
        panic!()
    };
    assert!(i.reveal);
}

/// `D-086`: a sorted run shows the four lists, and a record's labels are on
/// its row where they cannot be missed.
#[test]
fn a_sorted_run_draws_the_four_lists_with_every_label_on_the_row() {
    use dr_core::compound::CompoundRef;
    use dr_core::outcome::{
        DoseBasis, EvidenceClass, GapType, Outcome, OutcomeAmounts, OutcomeLabels, OutcomeList,
        OutcomeLists, OutcomeRecord, SafetyLabel, TissueLabel,
    };
    use dr_core::{LevelUnits, SlotFailure};

    let mut report = common::curated();
    let anchor = &report.emitted_candidates[0];
    let labels = |approved: bool, safety, class, tissue, dose| OutcomeLabels {
        regulatory_status: if approved { "approved" } else { "unresolved" }.into(),
        approved_drug: approved,
        safety,
        evidence_class: class,
        tissue,
        dose_basis: dose,
        measurand: Some(dr_core::Measurand::Transcript),
        levels_context: Some(dr_core::ContextMatch::Transferred),
        evidence_tier: Some(dr_core::provenance::EvidenceTier::Primary),
        effect_source: Some("PMID:1".into()),
        condition: None,
        identity_from_label_of: None,
        exposure: dr_core::exposure::Exposure::NotAssessed,
        opposing_measurements: 0,
    };
    let records = vec![
        OutcomeRecord {
            compound: anchor.candidate.compound().clone(),
            target: anchor.candidate.target().clone(),
            source_engine: anchor.source_engine.clone(),
            detail: dr_core::outcome::RecordDetail::Emitted { index: 0 },
            outcome: Outcome {
                list: OutcomeList::Reachable,
                gap: None,
                reason: "moves the target in the right tissue at an approved dose".into(),
                missing: None,
                amounts: Some(OutcomeAmounts {
                    fold_change: 2.0,
                    baseline_level: Some(2.0),
                    resulting_level: Some(4.0),
                    reference_level: Some(10.0),
                    units: Some(LevelUnits::Tpm),
                    levels_source: Some("a test atlas".into()),
                    reach: Some(0.4),
                }),
                labels: labels(
                    true,
                    SafetyLabel::Passed,
                    EvidenceClass::Measured,
                    TissueLabel::Matched,
                    DoseBasis::ApprovedHuman,
                ),
            },
        },
        OutcomeRecord {
            compound: CompoundRef::unresolved("BRD-EXAMPLE"),
            target: anchor.candidate.target().clone(),
            source_engine: "Engine S (test)".into(),
            detail: dr_core::outcome::RecordDetail::NotCarried,
            outcome: Outcome {
                list: OutcomeList::Unresolved,
                gap: Some(GapType::NoData),
                reason: "proposed, with no measured or predicted amount".into(),
                missing: Some("how much the compound changes the target".into()),
                amounts: None,
                labels: labels(
                    false,
                    SafetyLabel::Flagged {
                        failure: SlotFailure::DirectionCheckNotPassed,
                    },
                    EvidenceClass::None,
                    TissueLabel::None,
                    DoseBasis::Unspecified,
                ),
            },
        },
    ];
    report.outcomes = OutcomeLists::Sorted { records };

    let (dir, runs) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    open(&mut h, runs.curated);
    if let View::Inspect(i) = &mut h.state_mut().view {
        **i = dr_console::inspect::Inspector::with_view(i.run.clone(), CaseView::new(report, None));
    }
    settle(&mut h);
    // The result is a sentence naming the drug, before any count (`D-100`).
    assert!(
        has(&h, "1 drug looks worth trying next: Allopurinol"),
        "the result must name the drug, not count lists"
    );
    assert!(has(&h, "What next:"));
    // The counts are still there, in words, and say drugs as well as pairings.
    assert!(has(&h, "WORTH TRYING NEXT"));
    assert!(has(&h, "CANNOT BE JUDGED YET"));
    assert!(has(&h, "1 of 2"));
    assert!(has(&h, "1 approved drug"));
    // Every group and every row of labels carries a "?" that explains it.
    assert!(h.query_all_by_label("?").count() >= 6);
    assert!(has(&h, "Reach 0.40"));
    assert!(has(&h, "NOT a context-matched figure"));
    assert!(has(&h, "How much the compound changes the target"));

    tab(&mut h, Tab::Candidates);
    assert!(has(
        &h,
        "WORTH TRYING NEXT · 1 PAIRING(S), 1 NAMING AN APPROVED DRUG"
    ));
    // Every label is on the row, for a record with an amount and one without.
    assert!(has(&h, "source tier: primary source"));
    assert!(has(&h, "measures mRNA"));
    assert!(has(&h, "levels context transferred"));
    assert!(has(&h, "condition not stated"));
    assert!(has(&h, "NO TISSUE EVIDENCE"));
    assert!(has(&h, "DOSE BASIS UNSPECIFIED"));
    assert!(has(&h, "direction check did not pass"));
    assert!(has(&h, "A passed safety check means only"));
    assert!(has(&h, "BRD-EXAMPLE on CDKL2"));
    assert!(has(&h, "NOT AN APPROVED DRUG"));
    assert!(has(&h, "SAFETY FLAG"));
    assert!(has(&h, "REACHES THE TESTED CONCENTRATION IN BLOOD"));
    assert!(has(&h, "BLOOD LEVEL ONLY"));
    h.get_by_label("Approved drugs only").click();
    settle(&mut h);
    assert!(!has(&h, "BRD-EXAMPLE on CDKL2"));
    assert!(has(
        &h,
        "CANNOT BE JUDGED YET · 1 PAIRING(S), 0 NAMING AN APPROVED DRUG"
    ));

    // Every figure on a result screen has a topic that describes it, and a
    // result's topic heads its bullets "How to read it": a reader of a
    // finished run is not choosing anything (`D-100`).
    use dr_console::help::{Help, Kind};
    for topic in [
        Help::WhatTheRunFound,
        Help::ListReachable,
        Help::ListDeliveryGap,
        Help::ListUnresolved,
        Help::ListRejected,
        Help::MissingMeasurement,
        Help::RecordLabels,
        Help::FourSlotCheck,
    ] {
        let t = topic.topic();
        assert_eq!(t.kind, Kind::Data, "{topic:?}");
        dr_console::help::open(&h.ctx, topic);
        settle(&mut h);
        assert!(has(&h, t.title), "{topic:?} does not draw its title");
        assert!(
            has(&h, "How to read it"),
            "{topic:?} asks a reader to choose"
        );
        assert!(
            !has(&h, "How to choose"),
            "{topic:?} asks a reader to choose"
        );
        h.get_by_label("Close").click();
        settle(&mut h);
    }
    // And every list's "?" is that list's own topic.
    for list in dr_core::outcome::OutcomeList::ALL {
        assert_eq!(
            Help::for_list(list).topic().title.to_lowercase(),
            list.plain_label(),
            "a list's help must be about that list"
        );
    }
}
