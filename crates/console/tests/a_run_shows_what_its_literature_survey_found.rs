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
use dr_run::{Recording, SurveySpec};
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
    let mut s = spec(root);
    let mut survey = SurveySpec::new(".dr-console/literature");
    survey.fetch_top = 7;
    survey.reader = Some(dr_sources::reader::ReaderModel::new(
        dr_sources::reader::Provider::ClaudeCode,
        "example-model",
    ));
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
    assert!(has(&h, "2 listed, 1 fetched, 1 read by a model"));
    assert!(has(&h, "Europe PMC reports 2 matching record(s)"));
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
    // A compound that is not an approved drug is shown in full, apart.
    assert!(has(&h, "LEADS THAT ARE NOT APPROVED DRUGS"));
    assert!(has(&h, "1. Placebol"));
    assert!(has(&h, "only an approved drug can be a result"));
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
    assert_eq!(e.reading, Choice::Use);
    assert_eq!((e.survey_fetch, e.survey_min_papers), (7, 2));
    // The recorded run was read by Claude Code; repeating it makes a new run,
    // and a new run reads with the model that runs on this computer.
    assert!(has(
        &h,
        "local:qwen3.8-27b reads 7 paper(s) on the gene whole"
    ));
    assert!(!has(&h, "claude-code:example-model reads"));
    assert!(has(&h, "Disease-model route: replication rule 2 paper(s)"));
    assert!(!has(&h, "EQUIVALENT COMMAND"));
}

/// `D-092`: one choice turns on finding the papers and reading them, and it
/// is never assumed.
#[test]
fn the_wizard_asks_once_whether_to_read_the_literature_and_assumes_nothing() {
    let (dir, Runs { curated, .. }) = seeded();
    let mut h = harness(app(Some(dir.path())));
    settle(&mut h);
    h.state_mut().open_run(curated);
    settle(&mut h);
    h.get_by_label("Run again with these inputs").click();
    settle(&mut h);
    // A run recorded without the literature repeats without it.
    assert_eq!(h.state().wizard.evidence.reading, Choice::Skip);
    assert!(has(&h, "Read the literature"));
    h.get_by_label("Back").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Evidence);
    // The card states the choice and what skipping costs, and nothing else:
    // what the run does with the papers is in its "?" (`D-097`).
    assert!(has(&h, "READ THE LITERATURE"));
    assert!(!has(&h, "Find the papers and have a model read them"));
    assert!(has(&h, "the run reports the paralog route only"));
    // One card, not two.
    assert!(!has(&h, "Literature survey") && !has(&h, "Paper reading by a model"));

    h.state_mut().wizard.evidence.reading = Choice::Unset;
    settle(&mut h);
    h.state_mut().wizard.evidence.reading = Choice::Use;
    settle(&mut h);
    assert!(has(&h, "Papers on the gene, read whole"));
    // What the run does with the papers, and what its readings are worth, are
    // in the card's "?" rather than on the step (`D-097`).
    assert!(!has(
        &h,
        "Europe PMC, PubMed, PMC, PubTator, Crossref, DOAJ"
    ));
    let topic = dr_console::help::Help::PaperReading.topic();
    assert!(
        topic
            .about
            .contains("Europe PMC, PubMed, PMC, PubTator, Crossref, DOAJ")
    );
    assert!(
        topic
            .choose
            .iter()
            .any(|c| c.contains("accuracy has not been measured"))
    );

    let ws = dr_console::workspace::Workspace::new(dir.path());
    let reader = dr_sources::reader::ReaderModel::new(
        dr_sources::reader::Provider::ClaudeCode,
        "example-model",
    );
    let blocks = |h: &H<'_>| {
        let e = &h.state().wizard.evidence;
        let mut probe = dr_console::wizard::EvidenceStep {
            reading: e.reading,
            survey_fetch: e.survey_fetch,
            survey_min_papers: e.survey_min_papers,
            reader: e.reader.clone(),
            reader_signed_in: e.reader_signed_in,
            ..Default::default()
        };
        for row in [
            &mut probe.redundancy,
            &mut probe.ema,
            &mut probe.cells,
            &mut probe.genes,
        ] {
            row.choice = Choice::Skip;
        }
        probe.blocks(&ws)
    };
    h.state_mut().wizard.evidence.reading = Choice::Unset;
    assert!(
        blocks(&h)
            .unwrap()
            .contains("Choose whether the run reads the literature")
    );
    h.state_mut().wizard.evidence.reading = Choice::Use;

    // There is no model to choose: the console reads with the one that runs
    // on this computer, so what can block is that it cannot run here.
    h.state_mut().wizard.evidence.reader_signed_in = false;
    let why = blocks(&h).unwrap();
    assert!(why.contains("cannot run here"), "{why}");
    assert!(why.contains("Turn reading off"), "{why}");
    h.state_mut().wizard.evidence.reader_signed_in = true;
    assert_eq!(blocks(&h), None);

    {
        let e = &mut h.state_mut().wizard.evidence;
        e.survey_min_papers = 2;
        e.reader_tool = Some("/somewhere/claude".into());
    }
    // One choice sets both halves of the run's spec.
    let spec = h.state().wizard.evidence.spec(&ws);
    assert!(spec.extract);
    let s = spec.survey.unwrap();
    assert_eq!(s.min_papers, Some(2));
    // Always the model that runs on this computer, never a saved choice.
    assert_eq!(
        s.reader,
        Some(dr_sources::reader::ReaderModel::default_reader())
    );
    assert_ne!(s.reader, Some(reader));
    assert_eq!(s.reader_tool, Some("/somewhere/claude".into()));
    assert!(s.policy().is_ok(), "the run can load what the wizard wrote");
    h.state_mut().wizard.evidence.reading = Choice::Skip;
    let spec = h.state().wizard.evidence.spec(&ws);
    assert!(!spec.extract && spec.survey.is_none());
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
