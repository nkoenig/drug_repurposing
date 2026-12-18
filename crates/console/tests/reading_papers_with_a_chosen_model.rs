//! `D-081`: signing in to Claude Code or the Codex CLI and choosing the
//! model that reads papers, headlessly. The tools here are stand-ins, so no
//! test runs a real tool or reaches a network.

mod common;

use common::{harness, seeded, settle};
use dr_console::ConsoleApp;
use dr_console::accounts::{Accounts, Login, Status, Tools};
use dr_console::app::View;
use dr_console::config::Config;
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
    assert!(
        has(&h, "local:qwen3.8-27b"),
        "with none chosen, the model on this computer reads"
    );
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
    for row in [&mut e.redundancy, &mut e.ema, &mut e.cells, &mut e.genes] {
        row.choice = Choice::Skip;
    }
    e.reading = Choice::Use;
    e.reader = Some(ReaderModel::scored_default());
    e.reader_signed_in = true;
    assert!(
        e.blocks(&ws)
            .unwrap()
            .contains("reads with an API key, which only the command line uses")
    );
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
    // The reading of the row's piece, as the signed-in tool would give it.
    let doc = dr_sources::bioc::parse_biocjson(ARTICLE).unwrap().remove(0);
    let set = dr_bench::extract_gold::GoldSet::from_yaml_file(&gold_path).unwrap();
    let row = &set.rows[0];
    let q = dr_bench::extract_gold::row_question(&doc, row).expect("the row's piece");
    let answer = serde_json::json!({
        "describes": "Nabumetone and utrophin in muscle cells.",
        "compound_column": "", "result_columns": [], "findings": [],
        "amounts": [{
            "agent": row.chemical.text, "agent_is_a_compound": true, "gene": row.gene.text,
            "measured_entity": "utrophin", "measured_entity_is_the_gene_product": true,
            "magnitude": 1.2, "magnitude_kind": "fold", "direction": "increase",
            "measurand": "protein", "system": "C2C12 cells", "condition": "4 days",
            "quote": row.quote
        }]
    });
    let reader = claude_code();
    let fetcher = dr_sources::Fetcher::new(Cache::new(ws.cache_dir())).unwrap();
    dr_survey::seed::reading(
        &fetcher, &reader, &q.topic, &q.genes, &q.page, q.index, &answer,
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
    assert!(has(&h, "If not used: no paper is listed or read"));
    h.state_mut().wizard.evidence.reading = Choice::Use;
    settle(&mut h);
    assert!(has(&h, "claude-code:claude-haiku-5-5"));
    assert!(has(&h, "Pieces per paper, for a drug and a target"));
    assert!(has(&h, "Papers on the gene, read whole"));
    assert!(has(&h, "Papers that must report an improvement"));
    assert!(has(
        &h,
        "one model call on your Claude (Claude Code) account"
    ));
    assert!(has(&h, "unmeasured: the gold set has not been scored"));
    h.get_by_label("Models…").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Models));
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
        "up to 3 piece(s) per paper for a drug and a target"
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
        command.contains("--reader claude-code:claude-haiku-5-5")
            && !command.contains("--no-literature"),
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

/// Models and Literature always lead back to the screen they were opened from.
#[test]
fn models_and_literature_lead_back_to_where_they_were_opened() {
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

    // From a run, through Models to Literature, and back to the run.
    h.state_mut().open_run(runs.curated);
    settle(&mut h);
    h.get_by_label("Models").click();
    settle(&mut h);
    h.get_by_label("Literature").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Literature));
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
        "arm, two inputs, two built in, threshold, own measurements, weights, breadth, reading and model: {helps}"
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

/// `D-093`: the open model that runs on this computer is offered with no
/// tool installed and no account, and choosing it needs no sign-in.
#[test]
fn the_model_on_this_computer_is_offered_with_no_account_and_chosen_in_one_click() {
    let (dir, _runs) = seeded();
    let mut h = harness(app_with(Some(dir.path()), FakeTools::default(), None));
    h.state_mut().view = View::Models;
    settle(&mut h);
    assert!(has(&h, "Qwen3.8-27B (4-bit)"));
    assert!(has(&h, "ON THIS COMPUTER"));
    assert!(has(&h, "no paper leaves the machine"));
    assert!(!h.state().accounts.is_signed_in(Provider::ClaudeCode));
    assert!(h.state().accounts.is_signed_in(Provider::Local));

    h.get_by_label("Read with this model").click();
    settle(&mut h);
    let local = ReaderModel::new(Provider::Local, "qwen3.8-27b");
    assert_eq!(h.state().config.reader, Some(local.clone()));
    assert!(h.state().wizard.evidence.reader_signed_in);
    // It reads under the score the program ships, with none taken here.
    assert!(
        Workspace::new(dir.path())
            .reading_trust(&local)
            .unwrap()
            .admits()
    );

    h.state_mut().view = View::Wizard;
    h.state_mut().wizard.workspace = Some(Workspace::new(dir.path()));
    h.state_mut().wizard.step = Step::Evidence;
    h.state_mut().wizard.evidence.reading = Choice::Use;
    settle(&mut h);
    assert!(has(&h, "local:qwen3.8-27b"));
    assert!(has(&h, "not needed: it runs on this computer"));
    assert!(has(&h, "Each piece is read on this computer"));

    // The note says where the model is, or that it will be downloaded.
    let spec = &dr_sources::local_model::QWEN_27B;
    let note = |d: Option<&Path>| dr_console::models::local_model_note(spec, d);
    assert!(note(None).contains("downloads it (16.6 GB) and llama.cpp."));
    assert!(note(Some(dir.path())).contains("downloads it (16.6 GB) and llama.cpp into"));
    let there = dir.path().join(spec.folder);
    std::fs::create_dir_all(&there).unwrap();
    std::fs::write(there.join(spec.file), "").unwrap();
    assert!(note(Some(dir.path())).contains("It is already in"));

    // Nothing was started, so stopping is a no-op that must not fail.
    dr_console::app::stop_local_models();
}
