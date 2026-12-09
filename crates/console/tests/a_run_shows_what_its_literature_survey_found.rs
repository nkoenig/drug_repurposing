//! A run that surveyed the literature shows what it found under its own
//! tab, apart from the paralog route's candidates, and the wizard asks for
//! the survey as it asks for every optional input (`D-084`).

mod common;

use common::{Runs, app, harness, seeded, settle, spec, traffic};
use dr_console::app::View;
use dr_console::inspect::Tab;
use dr_console::wizard::{Choice, Step};
use dr_core::disease_model::LiteratureEvidence;
use dr_layer3::RunStage;
use dr_run::{EvidenceArm, Recording, SurveySpec};
use egui_kittest::kittest::Queryable;

type H<'a> = egui_kittest::Harness<'a, dr_console::ConsoleApp>;

fn has(h: &H<'_>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

fn open(h: &mut H<'_>, id: i64, t: Tab) {
    h.state_mut().open_run(id);
    settle(h);
    if let View::Inspect(i) = &mut h.state_mut().view {
        i.tab = t;
    }
    settle(h);
}

/// Record a curated run whose report carries `literature`, under a spec
/// that asked for a survey.
fn record(root: &std::path::Path, literature: LiteratureEvidence) -> i64 {
    let ws = dr_console::workspace::Workspace::new(root);
    let mut s = spec(root, EvidenceArm::AllHeld);
    let mut survey = SurveySpec::search_and_fetch(".dr-console/literature");
    survey.fetch_top = 7;
    survey.min_papers = Some(2);
    s.survey = Some(survey);
    let mut report = common::curated();
    report.literature = literature;
    dr_console::bg::block_on(async {
        let r = Recording::begin(
            Some(&ws.store_path()),
            &s,
            "dr --survey layer3 run cases/cdkl5_n1.yaml".into(),
            &dr_rank::WeightVector::designed(),
        )
        .await
        .unwrap();
        r.case(None, &report, None).await.unwrap();
        r.finish(traffic(10, 0)).await.unwrap();
        r.run_id().unwrap().0
    })
}

#[test]
fn the_literature_tab_keeps_the_route_apart_and_says_what_each_lead_is_short_of() {
    let (dir, Runs { curated, .. }) = seeded();
    let report = dr_survey::seed::example::literature_report();
    let ran = record(
        dir.path(),
        LiteratureEvidence::Ran(Box::new(report.clone())),
    );
    let failed = record(
        dir.path(),
        LiteratureEvidence::Failed {
            why: "the search could not be reached".into(),
        },
    );
    let mut empty = report;
    empty.papers_read = 0;
    empty.emitted.clear();
    empty.leads.clear();
    empty.not_compounds = 0;
    empty.also_named.clear();
    let unread = record(dir.path(), LiteratureEvidence::Ran(Box::new(empty)));

    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);

    // A run made before surveys, or without one, says so.
    open(&mut h, curated, Tab::Literature);
    assert!(has(&h, "This run made no literature survey"));

    open(&mut h, failed, Tab::Literature);
    assert!(has(
        &h,
        "says nothing about the literature: the search could not be reached"
    ));

    open(&mut h, unread, Tab::Literature);
    assert!(has(&h, "No paper has been read by a model"));
    assert!(has(&h, "None."));
    assert!(!has(&h, "The safety check asks one thing"));

    open(&mut h, ran, Tab::Literature);
    assert!(has(
        &h,
        "2 papers match; 2 listed, 1 fetched, 1 read by a model"
    ));
    assert!(has(&h, "at least 1 independent paper(s)"));
    assert!(has(
        &h,
        "an improvement in a model is not an improvement in a patient"
    ));
    assert!(has(&h, "Not counted with the paralog route's candidates"));
    assert!(has(&h, "Examplamine"));
    assert!(has(&h, "network activity in GENE1-deficient neurons"));
    // Each lead says what it is short of.
    assert!(has(&h, "Hazardine"));
    assert!(has(&h, "boxed_warning names seizure"));
    assert!(has(&h, "reported by 1 paper(s), and the rule asks for 2"));
    assert!(has(
        &h,
        "Not an approved drug, so never emitted (1): Placebol"
    ));
    assert!(has(&h, "1 intervention(s) named are not compounds"));
    assert!(has(
        &h,
        "Examplamine is also considered on the paralog route"
    ));
    assert!(has(&h, "The safety check asks one thing"));
    // The paralog route's own tab is as it was.
    open(&mut h, ran, Tab::Candidates);
    assert!(has(&h, "Allopurinol on CDKL2"));
    assert!(has(
        &h,
        "Also named in this run's literature survey: Examplamine (PMID:101)"
    ));
    assert!(!has(&h, "Hazardine"));

    // The papers open on the Literature screen.
    open(&mut h, ran, Tab::Literature);
    h.get_by_label("Open the papers").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Literature));

    // Repeating the run brings its survey and its rule back.
    open(&mut h, ran, Tab::Summary);
    h.get_by_label("Run again with these inputs").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Review);
    let e = &h.state().wizard.evidence;
    assert_eq!(e.survey, Choice::Use);
    assert_eq!((e.survey_fetch, e.survey_min_papers), (7, 2));
    assert!(has(
        &h,
        "fetch 7 paper(s), read 0; replication rule 2 paper(s); reader bar not set"
    ));
    assert!(has(&h, "--survey-min-papers 2"));
}

#[test]
fn the_wizard_asks_for_the_survey_and_its_rules_and_assumes_neither() {
    let (dir, Runs { curated, .. }) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    h.state_mut().open_run(curated);
    settle(&mut h);
    h.get_by_label("Run again with these inputs").click();
    settle(&mut h);
    // A run recorded without a survey repeats without one.
    assert_eq!(h.state().wizard.evidence.survey, Choice::Skip);
    assert!(has(&h, "Literature survey"));
    h.get_by_label("Back").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Evidence);
    assert!(has(&h, "Survey the literature on the case's gene"));
    assert!(has(&h, "the run reports the paralog route only"));

    h.state_mut().wizard.evidence.survey = Choice::Unset;
    settle(&mut h);

    h.state_mut().wizard.evidence.survey = Choice::Use;
    settle(&mut h);
    assert!(has(&h, "Papers fetched"));
    assert!(has(
        &h,
        "Both rules are the team's and neither has a default"
    ));

    let ws = dr_console::workspace::Workspace::new(dir.path());
    let reader = dr_sources::reader::ReaderModel::new(
        dr_sources::reader::Provider::ClaudeCode,
        "example-model",
    );
    let blocks = |h: &H<'_>| {
        let e = &h.state().wizard.evidence;
        let mut probe = dr_console::wizard::EvidenceStep {
            survey: e.survey,
            survey_fetch: e.survey_fetch,
            survey_read: e.survey_read,
            survey_min_papers: e.survey_min_papers,
            survey_bar: e.survey_bar.clone(),
            survey_min_proposed: e.survey_min_proposed,
            reader: e.reader.clone(),
            reader_signed_in: e.reader_signed_in,
            ..Default::default()
        };
        for row in [
            &mut probe.structures,
            &mut probe.redundancy,
            &mut probe.ema,
            &mut probe.cells,
            &mut probe.genes,
        ] {
            row.choice = Choice::Skip;
        }
        probe.reading = Choice::Skip;
        probe.blocks(&ws, true)
    };
    assert_eq!(blocks(&h), None, "search and fetch needs no model");
    h.state_mut().wizard.evidence.survey = Choice::Unset;
    assert!(
        blocks(&h)
            .unwrap()
            .contains("Choose whether the run surveys the literature")
    );
    h.state_mut().wizard.evidence.survey = Choice::Use;
    let s = h.state().wizard.evidence.spec(&ws).survey.unwrap();
    assert_eq!((s.read_top, s.min_papers, s.bar), (0, None, None));

    // Reading needs a chosen, signed-in model.
    {
        let e = &mut h.state_mut().wizard.evidence;
        e.survey_read = 3;
        e.reader = None;
    }
    assert!(blocks(&h).unwrap().contains("choose the model that reads"));
    h.state_mut().wizard.evidence.reader = Some(reader.clone());
    h.state_mut().wizard.evidence.reader_signed_in = false;
    assert!(blocks(&h).unwrap().contains("sign in to"));
    h.state_mut().wizard.evidence.reader_signed_in = true;
    assert_eq!(blocks(&h), None);

    // A bar is a percentage, and needs a score to hold to it.
    h.state_mut().wizard.evidence.survey_bar = "eighty".into();
    assert!(blocks(&h).unwrap().contains("a percentage above 0"));
    h.state_mut().wizard.evidence.survey_bar = "80%".into();
    assert!(blocks(&h).unwrap().contains("has no survey score"));
    let score = ws.survey_trust_path(&reader);
    std::fs::create_dir_all(score.parent().unwrap()).unwrap();
    std::fs::write(
        &score,
        r#"{"reader":"claude-code:example-model","gold_sha256":"0","pieces":4,"proposed":12,"correct":11,"scored_on":"2026-12-09"}"#,
    )
    .unwrap();
    assert_eq!(blocks(&h), None);
    {
        let e = &mut h.state_mut().wizard.evidence;
        e.survey_min_papers = 2;
        e.reader_tool = Some("/somewhere/claude".into());
    }
    let s = h.state().wizard.evidence.spec(&ws).survey.unwrap();
    assert_eq!((s.read_top, s.min_papers), (3, Some(2)));
    assert_eq!(s.reader, Some(reader));
    assert_eq!(s.reader_tool, Some("/somewhere/claude".into()));
    let bar = s.bar.unwrap();
    assert_eq!((bar.min_precision, bar.min_proposed), (0.8, 10));
    assert!(s.trust_score.is_some());
    assert!(
        s.policy(dir.path()).is_ok(),
        "the run can load what the wizard wrote"
    );
    settle(&mut h);
}

#[test]
fn a_run_that_surveys_shows_the_survey_as_its_last_stage() {
    let (dir, _) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    let (mut run, tx) = dr_console::runner::RunHandle::driven_for_test();
    run.surveys = true;
    h.state_mut().wizard.track(run, "cdkl5_n1".into());
    h.state_mut().wizard.step = Step::Run;
    tx.send(dr_console::runner::RunEvent::Stage(
        RunStage::SurveyingLiterature,
    ))
    .unwrap();
    settle(&mut h);
    assert!(has(&h, "Literature survey · papers on the gene"));
    assert_eq!(
        h.state().wizard.running().next().unwrap().handle.stage,
        Some(RunStage::SurveyingLiterature)
    );

    // A run that does not survey has no such stage.
    let (other, _tx) = dr_console::runner::RunHandle::driven_for_test();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    h.state_mut().wizard.track(other, "adss1".into());
    h.state_mut().wizard.step = Step::Run;
    settle(&mut h);
    assert!(!has(&h, "Literature survey · papers on the gene"));
}
