//! The Literature screen over a seeded cache: an overview table of papers,
//! and a page per paper with its text, tables, figures and what was read.

mod common;

use common::{harness, settle};
use dr_console::ConsoleApp;
use dr_console::accounts::{Accounts, Login, Status, Tools};
use dr_console::app::View;
use dr_console::config::Config;
use dr_console::literature::{Sort, Tab, sorted_order};
use dr_console::workspace::Workspace;
use dr_sources::cache::Cache;
use dr_sources::reader::{Provider, ReaderModel};
use dr_survey::seed;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Claude Code, signed in, at `bin`.
struct SignedIn {
    bin: Option<PathBuf>,
}

impl Tools for SignedIn {
    fn find(&self, p: Provider) -> Option<PathBuf> {
        self.bin.clone().filter(|_| p == Provider::ClaudeCode)
    }
    fn status(&self, _: Provider, _: &Path) -> Result<Status, String> {
        Ok(Status::SignedIn { plan: None })
    }
    fn login(&self, _: Provider, _: &Path) -> Result<Box<dyn Login>, String> {
        Err("not in this test".into())
    }
    fn logout(&self, _: Provider, _: &Path) -> Result<(), String> {
        Err("not in this test".into())
    }
}

fn has(h: &Harness<'_, ConsoleApp>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

fn open(dir: &Path, bin: Option<PathBuf>, reader: bool) -> Harness<'static, ConsoleApp> {
    seed::example::seed_all(&Cache::new(Workspace::new(dir).cache_dir())).unwrap();
    let app = ConsoleApp::with_accounts(
        Config {
            workspace: Some(dir.to_path_buf()),
            reader: reader.then(|| ReaderModel::new(Provider::ClaudeCode, "example-model")),
            ..Config::default()
        },
        false,
        Accounts::new(Arc::new(SignedIn { bin })),
    );
    let mut h = harness(app);
    h.get_by_label("Literature").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Literature));
    h
}

fn search(h: &mut Harness<'_, ConsoleApp>) {
    // The scratch cache holds Europe PMC's answer and no other index's.
    h.state_mut().literature.indexes = vec![dr_survey::Index::EuropePmc];
    h.state_mut().literature.gene = "GENE1".into();
    h.state_mut().literature.disease = "GENE1 deficiency".into();
    h.get_by_label("Search").click();
    settle(h);
}

#[test]
fn a_search_fills_the_overview_table_and_a_click_opens_the_papers_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path(), None, false);
    assert!(has(&h, "nothing here reaches a run or fills a slot"));

    // Nothing typed: told so, nothing searched.
    h.get_by_label("Search").click();
    settle(&mut h);
    assert!(has(&h, "Type a gene symbol to search for."));

    search(&mut h);
    assert!(
        has(&h, "2 papers listed of 2 matching."),
        "the search's result"
    );
    assert!(has(&h, "An example screen in GENE1 neurons"));
    assert!(has(&h, "A GENE1 review with no PMC copy"));
    assert!(has(&h, "2 of 2 papers in view"));

    // Filters and sorting narrow and reorder the same rows.
    h.state_mut().literature.only_full_text = true;
    assert_eq!(h.state().literature.visible(), [0]);
    h.state_mut().literature.only_full_text = false;
    h.state_mut().literature.filter = "review".into();
    assert_eq!(h.state().literature.visible(), [1]);
    h.state_mut().literature.filter.clear();
    for sort in [
        Sort::Newest,
        Sort::MostCited,
        Sort::MostFindings,
        Sort::Relevance,
    ] {
        h.state_mut().literature.sort = sort;
        assert_eq!(h.state().literature.visible().len(), 2);
    }
    h.run();

    // This test is about a console with no model chosen.
    h.state_mut().config.reader = None;
    // Fetch what PMC holds, from the overview.
    h.get_by_label("Fetch the next 1").click();
    settle(&mut h);
    assert!(has(&h, "Fetched 1 paper(s)."));
    assert!(has(&h, "fetched"), "the row's depth");

    // The compounds tab is empty until something is read.
    h.get_by_label("Compounds found").click();
    h.run();
    assert!(has(&h, "No read paper's findings name a compound yet."));
    h.get_by_label("Papers found").click();
    h.run();

    // Click the row: its page.
    h.get_by_label("An example screen in GENE1 neurons").click();
    settle(&mut h);
    let open = h.state().literature.open.as_ref().expect("a page is open");
    assert_eq!(open.row.key, "PMID:101");
    assert!(has(&h, "PMC open-access store, version 2, licence CC BY"));
    assert!(has(&h, "an author manuscript, not the published version"));
    assert!(has(&h, "No piece has been read by a model yet."));
    for label in ["Results text", "Table 1", "Fig. 1", "Table S1", "Table S2"] {
        assert!(has(&h, label), "{label}");
    }
    assert!(has(
        &h,
        "Methods (methods.pdf): a PDF is not read as a table"
    ));
    assert!(has(&h, "No model is chosen"));

    // No model: the page offers Models.
    h.get_by_label("Models…").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Models));
    h.state_mut().show_screen(View::Literature);
    settle(&mut h);
    assert!(
        h.state().literature.open.is_some(),
        "the page is kept between visits"
    );

    h.get_by_label("Back to the survey").click();
    settle(&mut h);
    assert!(h.state().literature.open.is_none());

    // A paper with no PMC copy: its abstract until fetched, then the reason.
    h.state_mut()
        .literature
        .open_paper(&Workspace::new(dir.path()), "PMID:102");
    settle(&mut h);
    assert!(has(&h, "Not fetched yet."));
    h.get_by_label("Fetch this paper").click();
    settle(&mut h);
    assert!(has(
        &h,
        "This record has no PMC copy, so only its abstract is here."
    ));
}

#[test]
fn a_saved_survey_is_there_on_the_next_launch() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path(), None, false);
    search(&mut h);
    drop(h);
    let mut h = open(dir.path(), None, false);
    assert!(
        has(&h, "2 papers listed of 2 matching"),
        "the only survey opens by itself"
    );
    assert_eq!(h.state().literature.gene, "GENE1");
    h.get_by_label("gene1").click();
    settle(&mut h);
    assert!(h.state().literature.survey.is_some());
}

#[test]
fn without_a_workspace_the_screen_asks_for_one() {
    let mut h = harness(common::app(None));
    h.state_mut().show_screen(View::Literature);
    settle(&mut h);
    assert!(has(&h, "Choose a workspace first"));
}

#[test]
fn a_tables_rows_sort_by_a_column_numbers_as_numbers_and_empty_cells_last() {
    let rows: Vec<Vec<String>> = [["b", "10"], ["a", "9"], ["c", ""], ["", "x"]]
        .iter()
        .map(|r| r.iter().map(|c| c.to_string()).collect())
        .collect();
    assert_eq!(
        sorted_order(&rows, 1, true),
        [3, 0, 1, 2],
        "text after numbers, reversed"
    );
    assert_eq!(sorted_order(&rows, 1, false), [1, 0, 3, 2]);
    assert_eq!(sorted_order(&rows, 0, false), [1, 0, 2, 3]);
    assert_eq!(sorted_order(&rows, 7, true), [0, 1, 2, 3], "no such column");
}

/// Step until the open page has nothing fetching or reading.
fn wait(h: &mut Harness<'_, ConsoleApp>) {
    for _ in 0..40 {
        settle(h);
        if !h.state().literature.open.as_ref().unwrap().is_busy() {
            break;
        }
    }
}

#[cfg(unix)]
#[test]
fn a_signed_in_model_reads_the_pieces_and_the_findings_reach_the_overview() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    // Answers every question the same way: one finding the table bears out,
    // one it does not.
    let answer = serde_json::json!({"type":"result","subtype":"success","is_error":false,
    "structured_output": {
        "describes": "An example piece.", "compound_column": "Product Name",
        "result_columns": ["Recovery"],
        "findings": [
            {"intervention": "Examplamine", "intervention_is_a_compound": true,
             "system": "GENE1 neurons", "readout": "recovery", "effect": "improved",
             "value": "", "quote": "Examplamine", "where": ""},
            {"intervention": "Madeupol", "intervention_is_a_compound": true,
             "system": "", "readout": "", "effect": "worsened",
             "value": "", "quote": "Madeupol", "where": ""}
        ],
        "amounts": [
            {"agent": "Examplamine", "agent_is_a_compound": true, "gene": "GENE2",
             "measured_entity": "GENE2 mRNA", "measured_entity_is_the_gene_product": true,
             "magnitude": 64, "magnitude_kind": "residual_level", "direction": "increase",
             "measurand": "transcript", "system": "GENE1-deficient neurons", "condition": "",
             "quote": "Examplamine restored network activity to 64% of control"}
        ]}});
    let tool = dir.path().join("claude");
    std::fs::write(
        &tool,
        format!("#!/bin/sh\ncat >/dev/null\nprintf '%s\\n' '{answer}'\n"),
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut h = open(dir.path(), Some(tool), true);
    let ctx = h.ctx.clone();
    h.state_mut().accounts.refresh(Provider::ClaudeCode, &ctx);
    settle(&mut h);
    search(&mut h);
    // As a run leaves it: the genes whose amounts are asked for.
    h.state_mut().literature.survey.as_mut().unwrap().genes = vec!["GENE2".into()];
    h.get_by_label("An example screen in GENE1 neurons").click();
    settle(&mut h);
    h.get_by_label("Fetch this paper").click();
    settle(&mut h);
    assert!(has(&h, "Read 6 unread piece(s) with example-model"));

    // One piece by its own button, then the rest together.
    h.query_all_by_label("Read").next().unwrap().click();
    wait(&mut h);
    // The abstract, which the button for the rest leaves out.
    assert!(has(&h, "Read 6 unread piece(s) with example-model"));
    h.get_by_label("Read 6 unread piece(s) with example-model")
        .click();
    wait(&mut h);

    // Open every piece: text, tables and figures are drawn.
    assert_eq!(h.query_all_by_label("Show it").count(), 5);
    assert_eq!(
        h.query_all_by_label("Hide it").count(),
        2,
        "figures start open"
    );
    h.query_all_by_label("Show it").next().unwrap().click();
    settle(&mut h);
    assert_eq!(h.state().literature.open.as_ref().unwrap().toggled, [0]);
    h.state_mut().literature.open.as_mut().unwrap().toggled = vec![0, 1, 2, 5, 6];
    settle(&mut h);
    assert!(has(&h, "3 of 3 rows, 3 columns"));
    assert!(
        has(&h, "The image was fetched and cannot be drawn here"),
        "the fixture is no real image"
    );
    h.query_all_by_label("Recovery").next().unwrap().click();
    settle(&mut h);
    assert!(has(&h, "Recovery (largest first)"));
    h.get_by_label("Recovery (largest first)").click();
    settle(&mut h);
    assert!(has(&h, "Recovery (smallest first)"));
    let page = h
        .state()
        .literature
        .open
        .as_ref()
        .unwrap()
        .page
        .clone()
        .unwrap();
    let c = page.counts();
    assert_eq!(
        c.pieces_read,
        7,
        "{:?}",
        h.state().literature.open.as_ref().unwrap().problem
    );
    assert_eq!(c.compounds, ["Examplamine"]);
    assert!(has(&h, "Read by claude-code:example-model"));
    assert!(has(&h, "Compounds are named in column “Product Name”"));
    assert!(has(&h, "What was measured is in: Recovery."));
    assert!(has(&h, "Recovery = 0.64"), "the table's own value");

    // An amount is kept only from a piece whose text holds its quote, and a
    // person's verdict on it is recorded for the team (`D-092`).
    let amounts = page.amounts().count();
    assert!(amounts >= 1, "the results text states it");
    assert!(
        amounts < c.pieces_read,
        "a table's rows and a legend without the quote keep none"
    );
    assert!(has(&h, "AMOUNTS READ"));
    let ws = dr_console::workspace::Workspace::new(dir.path());
    assert!(dr_console::reviews::load_reviews(&ws).unwrap().is_empty());
    h.query_all_by_label("Disagree").next().unwrap().click();
    settle(&mut h);
    assert!(has(&h, "Review recorded to"));
    let reviews = dr_console::reviews::load_reviews(&ws).unwrap();
    assert_eq!(reviews.len(), 1);
    let r = &reviews[0];
    assert_eq!(
        (r.pmid, r.chemical.as_str(), r.gene.as_str(), r.verdict),
        (
            101,
            "Examplamine",
            "GENE2",
            dr_console::reviews::Verdict::Disagree
        )
    );
    assert_eq!(r.fold_change, Some(64.0));
    assert_eq!(r.reader, "claude-code:example-model");
    assert!(has(
        &h,
        "were not kept, because the piece does not bear them out"
    ));

    // Sort the supplementary table by its result column.
    let s1 = page
        .pieces
        .iter()
        .position(|p| p.label == "Table S1")
        .unwrap();
    h.state_mut()
        .literature
        .open
        .as_mut()
        .unwrap()
        .sorted
        .insert(s1, (2, true));
    h.run();

    // Fetching again keeps what was read.
    h.get_by_label("Fetch again").click();
    settle(&mut h);
    let again = h
        .state()
        .literature
        .open
        .as_ref()
        .unwrap()
        .page
        .clone()
        .unwrap();
    assert_eq!(again.counts().pieces_read, 7);

    // Back on the overview the row and the compounds tab say what was found.
    h.get_by_label("Back to the survey").click();
    settle(&mut h);
    let survey = h.state().literature.survey.clone().unwrap();
    let counts = survey.row("PMID:101").unwrap().counts.clone().unwrap();
    assert_eq!(
        (counts.pieces_read, counts.pieces, counts.findings),
        (7, 7, 2)
    );
    assert!(
        has(&h, "READ 7/7") || has(&h, "read 7/7"),
        "the row's depth"
    );
    h.state_mut().literature.tab = Tab::Compounds;
    h.run();
    assert!(has(&h, "not resolved to a drug"));
    h.get_by_label("PMID:101").click();
    settle(&mut h);
    assert!(
        h.state().literature.open.is_some(),
        "a compound's paper opens its page"
    );
}

#[cfg(unix)]
#[test]
fn a_reading_that_fails_says_so_and_stops_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = open(dir.path(), Some(dir.path().join("no-such-tool")), true);
    let ctx = h.ctx.clone();
    h.state_mut().accounts.refresh(Provider::ClaudeCode, &ctx);
    settle(&mut h);
    search(&mut h);
    h.get_by_label("An example screen in GENE1 neurons").click();
    settle(&mut h);
    h.get_by_label("Fetch this paper").click();
    settle(&mut h);
    h.get_by_label("Read 6 unread piece(s) with example-model")
        .click();
    for _ in 0..20 {
        settle(&mut h);
    }
    let open = h.state().literature.open.as_ref().unwrap();
    assert!(!open.is_busy());
    let problem = open.problem.clone().expect("the failure is shown");
    assert!(
        problem.starts_with("Results text was not read: "),
        "{problem}"
    );
    assert_eq!(open.page.as_ref().unwrap().counts().pieces_read, 0);
}
