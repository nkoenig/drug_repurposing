//! `D-081`: signing in to Claude Code or the Codex CLI, choosing the model
//! that reads papers, and reading and reviewing one paper with it,
//! headlessly. The tools here are stand-ins and every reading comes from the
//! cache, so no test runs a real tool or reaches a network.

mod common;

use common::{harness, seeded, settle};
use dr_console::ConsoleApp;
use dr_console::accounts::{Accounts, Login, Status, Tools};
use dr_console::app::View;
use dr_console::config::Config;
use dr_console::papers::{self, Verdict};
use dr_console::wizard::{Choice, Step};
use dr_console::workspace::Workspace;
use dr_core::provenance::DbSource;
use dr_sources::cache::{Cache, CacheKey};
use dr_sources::reader::{Provider, ReaderModel};
use egui_kittest::kittest::Queryable;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const ARTICLE: &str =
    include_str!("../../layer2/tests/fixtures/utrn/biocjson_22028826_trimmed.json");
const READING: &str = include_str!("../../layer2/tests/fixtures/utrn/reading_nabumetone_utrn.json");

fn has(h: &egui_kittest::Harness<'_, ConsoleApp>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// Stand-ins for `claude` and `codex`. Only the listed tools are installed;
/// a login signs in at once, or never finishes when `hangs`.
#[derive(Clone, Default)]
struct FakeTools {
    installed: Vec<Provider>,
    signed_in: Arc<Mutex<BTreeMap<Provider, bool>>>,
    hangs: bool,
    logout_fails: bool,
}

struct FakeLogin {
    finished: bool,
}

impl Login for FakeLogin {
    fn output(&self) -> Vec<String> {
        vec!["Opening https://claude.ai/oauth/authorize in your browser".into()]
    }
    fn finished(&mut self) -> bool {
        self.finished
    }
    fn cancel(&mut self) {
        self.finished = true;
    }
}

impl Tools for FakeTools {
    fn find(&self, p: Provider) -> Option<PathBuf> {
        self.installed
            .contains(&p)
            .then(|| PathBuf::from(format!("/fake/{}", p.cli_binary().unwrap())))
    }
    fn status(&self, p: Provider, _: &Path) -> Result<Status, String> {
        Ok(
            if self
                .signed_in
                .lock()
                .unwrap()
                .get(&p)
                .copied()
                .unwrap_or(false)
            {
                Status::SignedIn {
                    plan: Some("max".into()),
                }
            } else {
                Status::SignedOut
            },
        )
    }
    fn login(&self, p: Provider, _: &Path) -> Result<Box<dyn Login>, String> {
        if !self.hangs {
            self.signed_in.lock().unwrap().insert(p, true);
        }
        Ok(Box::new(FakeLogin {
            finished: !self.hangs,
        }))
    }
    fn logout(&self, p: Provider, _: &Path) -> Result<(), String> {
        if self.logout_fails {
            return Err("not signed in".into());
        }
        self.signed_in.lock().unwrap().insert(p, false);
        Ok(())
    }
}

fn claude_signed_in() -> FakeTools {
    let t = FakeTools {
        installed: vec![Provider::ClaudeCode],
        ..FakeTools::default()
    };
    t.signed_in
        .lock()
        .unwrap()
        .insert(Provider::ClaudeCode, true);
    t
}

fn app_with(ws: Option<&Path>, tools: FakeTools, reader: Option<ReaderModel>) -> ConsoleApp {
    ConsoleApp::with_accounts(
        Config {
            workspace: ws.map(Path::to_path_buf),
            reader,
            ..Config::default()
        },
        false,
        Accounts::new(Arc::new(tools)),
    )
}

/// A Claude Code reader, and the fixture's reading as Claude Code returns it.
fn claude_code() -> ReaderModel {
    ReaderModel::new(Provider::ClaudeCode, "claude-haiku-5-5")
}

fn as_claude_code_result(anthropic_message: &str) -> String {
    let proposal = dr_sources::anthropic::parse_response(anthropic_message).unwrap();
    serde_json::json!({
        "type": "result", "subtype": "success", "is_error": false,
        "structured_output": proposal
    })
    .to_string()
}

fn cache_article(ws: &Workspace, pmid: u32, body: &str) {
    let p = dr_core::Pmid::new(pmid).unwrap();
    Cache::new(ws.cache_dir())
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                dr_sources::pubtator::urls::export_biocjson(&[p], true),
            ),
            body,
        )
        .unwrap();
}

#[test]
fn signing_in_runs_the_tools_login_and_the_chosen_model_reaches_the_wizard() {
    let (dir, _runs) = seeded();
    let tools = FakeTools {
        installed: vec![Provider::ClaudeCode],
        ..FakeTools::default()
    };
    let mut h = harness(app_with(Some(dir.path()), tools, None));
    h.state_mut().view = View::Models;
    settle(&mut h);
    assert!(
        has(&h, "NOT SIGNED IN"),
        "Claude Code is installed and signed out"
    );
    assert!(has(&h, "NOT INSTALLED"), "Codex is not installed");
    assert!(has(&h, "None chosen"));
    assert!(has(&h, "run `claude auth login` in a terminal"));

    h.get_by_label("Sign in").click();
    settle(&mut h);
    assert!(h.state().accounts.is_signed_in(Provider::ClaudeCode));
    assert!(has(&h, "SIGNED IN"));
    assert!(has(&h, "max"), "the plan the tool reports");

    let reader = claude_code();
    h.state_mut().choose_reader(reader.clone());
    settle(&mut h);
    assert_eq!(h.state().config.reader, Some(reader.clone()));
    assert_eq!(h.state().wizard.evidence.reader, Some(reader.clone()));
    assert!(h.state().wizard.evidence.reader_signed_in);
    assert!(has(&h, "unmeasured: the gold set has not been scored"));
    // The gold set ships in the program, so any project folder can score.
    assert!(has(&h, "Scoring reads 40 gold rows"));

    h.get_by_label("Sign claude out on this computer").click();
    settle(&mut h);
    assert!(!h.state().accounts.is_signed_in(Provider::ClaudeCode));
    assert!(!h.state().wizard.evidence.reader_signed_in);
}

#[test]
fn a_login_still_in_the_browser_shows_its_output_and_can_be_cancelled() {
    let (dir, _runs) = seeded();
    let tools = FakeTools {
        installed: vec![Provider::ClaudeCode, Provider::Codex],
        hangs: true,
        logout_fails: true,
        ..FakeTools::default()
    };
    let mut h = harness(app_with(Some(dir.path()), tools, None));
    h.state_mut().view = View::Models;
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().accounts.sign_in(Provider::Codex, &ctx);
    settle(&mut h);
    assert!(has(&h, "Finish signing in in your browser."));
    assert!(has(&h, "Opening https://claude.ai/oauth/authorize"));
    assert!(has(&h, "run `codex login` in a terminal"));
    h.get_by_label("Cancel").click();
    settle(&mut h);
    assert!(
        !h.state()
            .accounts
            .get(Provider::Codex)
            .unwrap()
            .is_logging_in()
    );
    assert!(!h.state().accounts.is_signed_in(Provider::Codex));

    // A sign-out the tool refuses is said so.
    h.state_mut().accounts.sign_out(Provider::Codex, &ctx);
    settle(&mut h);
    assert!(has(&h, "Sign-out failed: not signed in"));
}

#[test]
fn an_api_reader_cannot_read_in_the_console() {
    let (dir, _runs) = seeded();
    let ws = Workspace::new(dir.path());
    let mut e = dr_console::wizard::EvidenceStep::default();
    for row in [
        &mut e.structures,
        &mut e.redundancy,
        &mut e.ema,
        &mut e.cells,
        &mut e.genes,
    ] {
        row.choice = Choice::Skip;
    }
    e.reading = Choice::Use;
    e.reader = Some(ReaderModel::scored_default());
    e.reader_signed_in = true;
    assert!(
        e.blocks(&ws, true)
            .unwrap()
            .contains("reads with an API key, which only the command line uses")
    );
}

#[test]
fn a_paper_is_read_one_statement_at_a_time_and_a_review_is_recorded() {
    let (dir, _runs) = seeded();
    let ws = Workspace::new(dir.path());
    cache_article(&ws, 22028826, ARTICLE);
    let doc = dr_sources::bioc::parse_biocjson(ARTICLE).unwrap().remove(0);
    let statements = papers::statements(&doc);
    let (i, s) = statements
        .iter()
        .enumerate()
        .find(|(_, s)| {
            s.sentence.contains("1.2-fold increase in utrophin protein")
                && s.chemical.eq_ignore_ascii_case("nabumetone")
        })
        .expect("the RESULTS sentence is a candidate statement");
    let passage = &doc.passages[s.passage_index];
    let request = dr_sources::anthropic::ExtractionRequest {
        pmid: 22028826,
        section: passage.section.as_str(),
        passage: &passage.text,
        chemical: &s.chemical,
        gene: &s.gene,
    };
    let reader = claude_code();
    Cache::new(ws.cache_dir())
        .put(
            &reader.cache_key_for(&request, None),
            &as_claude_code_result(READING),
        )
        .unwrap();

    let mut h = harness(app_with(
        Some(dir.path()),
        claude_signed_in(),
        Some(reader.clone()),
    ));
    h.state_mut().view = View::Papers;
    h.state_mut().papers.pmid_text = "22028826".into();
    settle(&mut h);
    h.get_by_label("Open").click();
    settle(&mut h);
    assert_eq!(h.state().papers.statements, statements);
    assert!(has(&h, "candidate statement(s)"));
    h.get_by_label("Read with claude-haiku-5-5").click();
    settle(&mut h);
    assert!(
        has(&h, "the quote is in the article"),
        "the reading is verified"
    );
    assert!(has(&h, "1.20-fold"));
    let _ = i;

    h.get_by_label("Agree").click();
    settle(&mut h);
    let reviews = papers::load_reviews(&ws).unwrap();
    assert_eq!(reviews.len(), 1);
    let r = &reviews[0];
    assert_eq!(r.pmid, 22028826);
    assert_eq!(r.verdict, Verdict::Agree);
    assert_eq!(r.reader, reader.to_string());
    assert!(r.outcome.starts_with("verified"), "{}", r.outcome);
    assert!(has(&h, "REVIEWS OF THIS PAPER"));
    assert!(ws.reviews_path().starts_with(ws.console_dir()));
}

#[test]
fn a_paper_cannot_be_read_without_a_signed_in_reader() {
    let (dir, _runs) = seeded();
    let mut h = harness(app_with(
        Some(dir.path()),
        FakeTools::default(),
        Some(claude_code()),
    ));
    h.state_mut().view = View::Papers;
    settle(&mut h);
    assert!(has(&h, "claude-code:claude-haiku-5-5: not signed in"));
}

/// Scoring a reader from the console makes the command line's measurement,
/// and a workspace whose gold set is not the project's writes no score: a
/// precision over another file is not this reader's. A one-row gold set, its
/// article and the reading all come from the cache.
#[test]
fn scoring_from_the_console_measures_and_refuses_another_gold_set() {
    let (dir, _runs) = seeded();
    let ws = Workspace::new(dir.path());
    // Row 5 of the real gold set: nabumetone on utrophin protein. A Windows
    // checkout has CRLF line endings.
    let full = std::fs::read_to_string(common::repo().join("bench/extract/effect_size_gold.yaml"))
        .unwrap()
        .replace("\r\n", "\n");
    let start = full.find("  - n: 5\n").unwrap();
    let end = full.find("  - n: 6\n").unwrap();
    let gold_path = dir.path().join(dr_console::workspace::EXTRACTION_GOLD);
    std::fs::create_dir_all(gold_path.parent().unwrap()).unwrap();
    std::fs::write(&gold_path, format!("rows:\n{}", &full[start..end])).unwrap();

    let cache = Cache::new(ws.cache_dir());
    cache
        .put(
            &CacheKey::new(
                DbSource::PubTator,
                dr_sources::pubtator::urls::export_biocjson(
                    &[dr_core::Pmid::new(22028826).unwrap()],
                    true,
                ),
                chrono::Utc::now().date_naive(),
            ),
            ARTICLE,
        )
        .unwrap();
    let doc = dr_sources::bioc::parse_biocjson(ARTICLE).unwrap().remove(0);
    let at = doc
        .locate_verbatim("nabumetone treatment resulted in a 1.2-fold increase in utrophin protein")
        .unwrap();
    let passage = &doc.passages[at.passage_index];
    let request = dr_sources::anthropic::ExtractionRequest {
        pmid: 22028826,
        section: passage.section.as_str(),
        passage: &passage.text,
        chemical: "nabumetone",
        gene: "utrophin",
    };
    let reader = claude_code();
    cache
        .put(
            &reader.cache_key_for(&request, None),
            &as_claude_code_result(READING),
        )
        .unwrap();

    let mut h = harness(app_with(
        Some(dir.path()),
        claude_signed_in(),
        Some(reader.clone()),
    ));
    h.state_mut().view = View::Models;
    settle(&mut h);
    assert!(has(&h, "Scoring reads 1 gold rows"));
    h.get_by_label("Score on the gold set").click();
    for _ in 0..40 {
        settle(&mut h);
        if h.state().scoring.as_ref().is_some_and(|s| !s.is_running()) {
            break;
        }
    }
    let s = h.state().scoring.as_ref().unwrap();
    let result = s.result.as_ref().unwrap().as_ref().unwrap();
    assert!(
        result
            .lines
            .iter()
            .any(|l| l.contains("proposed 1: 1 agreed")),
        "{:?}",
        result.lines
    );
    let err = result.trust.as_ref().unwrap_err();
    assert!(
        err.contains("not bench/extract/effect_size_gold.yaml"),
        "{err}"
    );
    assert!(has(&h, "No score written"));
    assert!(!ws.reader_trust_path(&reader).exists());
    assert!(matches!(
        ws.reading_trust(&reader).unwrap(),
        dr_layer2::extract::ReadingTrust::Unmeasured
    ));
}

#[test]
fn the_evidence_step_shows_the_reader_its_score_and_its_account() {
    let (dir, _runs) = seeded();
    let mut h = harness(app_with(
        Some(dir.path()),
        claude_signed_in(),
        Some(claude_code()),
    ));
    settle(&mut h);
    h.state_mut().wizard.workspace = Some(Workspace::new(dir.path()));
    h.state_mut().wizard.step = Step::Evidence;
    h.state_mut().wizard.evidence.reading = Choice::Skip;
    settle(&mut h);
    assert!(has(&h, "If not used: no paper is read by a model"));
    h.state_mut().wizard.evidence.reading = Choice::Use;
    settle(&mut h);
    assert!(has(&h, "claude-code:claude-haiku-5-5"));
    assert!(has(&h, "Sentences per paper"));
    assert!(has(
        &h,
        "one model call on your Claude (Claude Code) account"
    ));
    assert!(has(&h, "unmeasured: the gold set has not been scored"));
    h.get_by_label("Models…").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Models));
}

/// Every outcome a reading can have is shown for what it is: a refusal by
/// verification, a model finding no effect size, and a reading that could
/// not be made at all. API readers are used so that the uncached one fails
/// for want of a key rather than starting a real tool.
#[test]
fn each_outcome_of_a_reading_is_shown_and_none_reads_as_another() {
    let (dir, runs) = seeded();
    let ws = Workspace::new(dir.path());
    cache_article(&ws, 22028826, ARTICLE);
    let doc = dr_sources::bioc::parse_biocjson(ARTICLE).unwrap().remove(0);
    let s0 = papers::statements(&doc)[0].clone();
    let finds_none = ReaderModel::scored_default();
    let inventive = ReaderModel::new(Provider::Anthropic, "claude-inventive");
    let unread = ReaderModel::new(Provider::Anthropic, "claude-uncached");
    let envelope = |proposal: serde_json::Value| {
        serde_json::json!({
            "content": [{"type": "text", "text": proposal.to_string()}],
            "stop_reason": "end_turn"
        })
        .to_string()
    };
    let none = serde_json::json!({
        "supports_effect_size": false, "agent": "", "agent_is_a_compound": false,
        "measured_entity": "", "measured_entity_is_the_gene_product": false,
        "magnitude": null, "magnitude_kind": "none", "direction": "not_stated",
        "measurand": "unspecified", "system": "", "condition": "", "quote": "",
        "rejection_reason": "rule 2: the number is not nabumetone's"
    });
    let invented = serde_json::json!({
        "supports_effect_size": true, "agent": "nabumetone", "agent_is_a_compound": true,
        "measured_entity": "utrophin protein", "measured_entity_is_the_gene_product": true,
        "magnitude": 9.0, "magnitude_kind": "fold", "direction": "increase",
        "measurand": "protein", "system": "C2C12 myotubes", "condition": "",
        "quote": "nabumetone raised utrophin protein ninefold", "rejection_reason": ""
    });
    let key_for = |r: &ReaderModel| {
        let passage = &doc.passages[s0.passage_index];
        r.cache_key_for(
            &dr_sources::anthropic::ExtractionRequest {
                pmid: 22028826,
                section: passage.section.as_str(),
                passage: &passage.text,
                chemical: &s0.chemical,
                gene: &s0.gene,
            },
            None,
        )
    };
    let cache = Cache::new(ws.cache_dir());
    cache.put(&key_for(&finds_none), &envelope(none)).unwrap();
    cache
        .put(&key_for(&inventive), &envelope(invented))
        .unwrap();

    let mut h = harness(app_with(Some(dir.path()), FakeTools::default(), None));
    settle(&mut h);
    // Opened from a recorded run, the screen offers the papers that run cites.
    h.state_mut().open_run(runs.curated);
    settle(&mut h);
    h.state_mut().open_papers();
    settle(&mut h);
    let cited = h.state().papers.cited.clone().expect("the run's papers");
    assert_eq!(cited.0, runs.curated);
    assert!(!cited.1.is_empty());
    assert!(has(&h, &format!("Run {} cites", runs.curated)));
    assert!(has(&h, "none chosen"));

    let ctx = h.ctx.clone();
    h.state_mut().papers.open(22028826, &ws, &ctx);
    settle(&mut h);
    h.state_mut().papers.read(0, &ws, finds_none, &ctx);
    settle(&mut h);
    assert!(has(&h, "rule 2: the number is not"));
    h.state_mut().papers.read(0, &ws, inventive, &ctx);
    settle(&mut h);
    assert!(has(&h, "verification refused it"));
    assert!(has(&h, "(checked against the article)"));
    h.state_mut().papers.read(0, &ws, unread, &ctx);
    settle(&mut h);
    assert!(has(&h, "could not read this"));
}

#[test]
fn a_missing_paper_and_an_abstract_only_paper_are_said_so() {
    let (dir, _runs) = seeded();
    let ws = Workspace::new(dir.path());
    cache_article(&ws, 1, ARTICLE);
    cache_article(
        &ws,
        22028826,
        include_str!("../../layer2/tests/fixtures/pubtator_biocjson_abstract_22028826.json"),
    );
    let mut h = harness(app_with(Some(dir.path()), FakeTools::default(), None));
    h.state_mut().view = View::Papers;
    settle(&mut h);
    let ctx = h.ctx.clone();
    h.state_mut().papers.open(1, &ws, &ctx);
    settle(&mut h);
    assert!(has(&h, "PubTator returned no document for PMID 1"));
    h.state_mut().papers.open(22028826, &ws, &ctx);
    settle(&mut h);
    assert!(has(
        &h,
        "PubTator holds only this paper's title and abstract"
    ));
}

/// A repeated run shows its reader on the review step, and its recorded
/// command carries it.
#[test]
fn the_review_step_names_the_reader_and_the_command_carries_it() {
    let (dir, runs) = seeded();
    let mut h = harness(app_with(
        Some(dir.path()),
        claude_signed_in(),
        Some(claude_code()),
    ));
    settle(&mut h);
    h.state_mut().open_run(runs.curated);
    settle(&mut h);
    h.get_by_label("Run again with these inputs").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, Step::Review);
    h.state_mut().wizard.evidence.reading = Choice::Use;
    h.state_mut().wizard.evidence.reader = Some(claude_code());
    settle(&mut h);
    assert!(has(
        &h,
        "claude-code:claude-haiku-5-5, up to 3 sentence(s) per paper"
    ));
    // The review step shows no command; the one recorded with the run
    // carries the reader.
    assert!(!has(&h, "EQUIVALENT COMMAND"));
    let ws = dr_console::workspace::Workspace::new(dir.path());
    let command = h
        .state()
        .wizard
        .evidence
        .spec(&ws)
        .equivalent_command(std::path::Path::new("cases/x.yaml"), None);
    assert!(
        command.contains("--extract --reader claude-code:claude-haiku-5-5"),
        "{command}"
    );
}

/// The Models screen says what is missing before a reader can be scored.
#[test]
fn a_reader_cannot_be_scored_signed_out_or_without_a_workspace() {
    let (dir, _runs) = seeded();
    let tools = FakeTools {
        installed: vec![Provider::ClaudeCode],
        ..FakeTools::default()
    };
    let mut h = harness(app_with(
        Some(dir.path()),
        tools.clone(),
        Some(claude_code()),
    ));
    h.state_mut().view = View::Models;
    settle(&mut h);
    assert!(has(&h, "Sign in to Claude (Claude Code) to score it."));

    let mut h = harness(app_with(None, tools, Some(claude_code())));
    h.state_mut().view = View::Models;
    settle(&mut h);
    assert!(has(
        &h,
        "Choose a workspace to see this model's gold-set score."
    ));
}

/// Models and Papers always lead back to the screen they were opened from.
#[test]
fn models_and_papers_lead_back_to_where_they_were_opened() {
    let (dir, runs) = seeded();
    let mut h = harness(app_with(Some(dir.path()), FakeTools::default(), None));
    settle(&mut h);
    assert!(matches!(h.state().view, View::Wizard));
    h.get_by_label("Models").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Models));
    h.get_by_label("Back to the run wizard").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Wizard));

    // From a run, through Models to Papers, and back to the run.
    h.state_mut().open_run(runs.curated);
    settle(&mut h);
    h.get_by_label("Models").click();
    settle(&mut h);
    h.get_by_label("Papers").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Papers));
    h.get_by_label(&format!("Back to run {}", runs.curated))
        .click();
    settle(&mut h);
    assert!(matches!(&h.state().view, View::Inspect(i) if i.run.row.run_id == runs.curated));

    // A screen's own button pressed again goes back too.
    h.get_by_label("Models").click();
    settle(&mut h);
    h.get_by_label("Models").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Inspect(_)));
}

/// Each decision on the evidence step has a tooltip, the harder ones a "?",
/// and a "?" opens what the decision is about and how to choose.
#[test]
fn decisions_carry_a_tooltip_and_the_harder_ones_an_explainer() {
    let (dir, _runs) = seeded();
    let mut h = harness(app_with(
        Some(dir.path()),
        claude_signed_in(),
        Some(claude_code()),
    ));
    settle(&mut h);
    h.state_mut().wizard.workspace = Some(Workspace::new(dir.path()));
    h.state_mut().wizard.step = Step::Evidence;
    h.state_mut().wizard.evidence.cells.choice = Choice::Use;
    h.state_mut().wizard.evidence.reading = Choice::Use;
    settle(&mut h);
    let helps = h.query_all_by_label("?").count();
    assert!(
        helps >= 10,
        "arm, four inputs, threshold, weights, breadth, reading and model: {helps}"
    );

    h.get_by_label("Use all evidence we hold").hover();
    settle(&mut h);
    assert!(has(&h, "Include the project's hand-entered measurements"));

    h.query_all_by_label("?").next().unwrap().click();
    settle(&mut h);
    assert!(has(&h, "Use all evidence, or run a blind test?"));
    assert!(has(&h, "How to choose"));
    assert!(has(
        &h,
        "Run a blind test to check what the pipeline would find"
    ));
    h.get_by_label("Close").click();
    settle(&mut h);
    assert!(!has(&h, "How to choose"));
}

/// Two runs that read papers with different models, caps or trust scores
/// are not a clean comparison.
#[test]
fn runs_read_by_different_readers_do_not_compare_clean() {
    use dr_console::compare::input_differences;
    use dr_run::{EvidenceArm, InputSpec};
    let mut a = InputSpec::new("/w", ".dr-cache", EvidenceArm::AllHeld);
    a.extract = true;
    a.reader = Some(ReaderModel::new(Provider::ClaudeCode, "claude-opus-5-5"));
    let mut b = a.clone();
    assert!(input_differences(&a, &b).is_empty());
    b.reader = Some(ReaderModel::new(Provider::Codex, "gpt-test"));
    assert!(input_differences(&a, &b).contains(&"paper reader"));
    let mut c = a.clone();
    c.extract_max_statements = Some(7);
    assert!(input_differences(&a, &c).contains(&"sentences read per paper"));
    let mut d = a.clone();
    d.reader_trust = Some("t.json".into());
    assert!(input_differences(&a, &d).contains(&"reader trust score"));
}
