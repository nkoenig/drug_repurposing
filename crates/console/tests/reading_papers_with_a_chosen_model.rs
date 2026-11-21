//! `D-081`: signing in to a model provider, choosing the model that reads
//! papers, and reading and reviewing one paper with it, headlessly. No key
//! here reaches a network: the model list is canned and the reading is
//! served from the cache.

mod common;

use common::{harness, seeded, settle};
use dr_console::ConsoleApp;
use dr_console::accounts::{Accounts, KeyStore, MemoryKeys, ModelLister};
use dr_console::app::View;
use dr_console::config::Config;
use dr_console::papers::{self, Verdict};
use dr_console::workspace::Workspace;
use dr_core::provenance::DbSource;
use dr_sources::cache::{Cache, CacheKey};
use dr_sources::reader::{ModelInfo, Provider, ReaderModel};
use egui_kittest::kittest::Queryable;
use std::sync::Arc;

const ARTICLE: &str =
    include_str!("../../layer2/tests/fixtures/utrn/biocjson_22028826_trimmed.json");
const READING: &str = include_str!("../../layer2/tests/fixtures/utrn/reading_nabumetone_utrn.json");

fn has(h: &egui_kittest::Harness<'_, ConsoleApp>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

/// A provider that accepts the key "good" and refuses anything else.
fn canned() -> ModelLister {
    Arc::new(|_p, key| {
        Box::pin(async move {
            if key == "good" {
                Ok(vec![
                    ModelInfo {
                        id: "model-a".into(),
                        display_name: Some("Model A".into()),
                    },
                    ModelInfo {
                        id: "model-b".into(),
                        display_name: None,
                    },
                ])
            } else {
                Err("ChatGPT (OpenAI) refused the key (HTTP 401 Unauthorized)".into())
            }
        })
    })
}

fn app_with(ws: &std::path::Path, keys: MemoryKeys, reader: Option<ReaderModel>) -> ConsoleApp {
    ConsoleApp::with_accounts(
        Config {
            workspace: Some(ws.to_path_buf()),
            reader,
            ..Config::default()
        },
        false,
        Accounts::new(Box::new(keys), canned()),
    )
}

fn typed(app: &mut ConsoleApp, p: Provider) -> &mut String {
    &mut app
        .accounts
        .accounts
        .iter_mut()
        .find(|a| a.provider == p)
        .unwrap()
        .typed
}

#[test]
fn a_key_is_kept_only_once_the_provider_accepts_it_and_the_chosen_model_reaches_the_wizard() {
    let (dir, _runs) = seeded();
    let mut h = harness(app_with(dir.path(), MemoryKeys::default(), None));
    settle(&mut h);
    h.state_mut().view = View::Models;
    settle(&mut h);
    assert!(has(&h, "NOT SIGNED IN"));
    assert!(has(&h, "None chosen"));

    // A refused key is not kept.
    *typed(h.state_mut(), Provider::OpenAi) = "bad".into();
    let ctx = h.ctx.clone();
    h.state_mut().accounts.sign_in(Provider::OpenAi, &ctx);
    settle(&mut h);
    assert!(h.state().accounts.key(Provider::OpenAi).is_none());
    assert!(has(&h, "Not signed in. ChatGPT (OpenAI) refused the key"));

    // An accepted one is, and its models are offered.
    *typed(h.state_mut(), Provider::OpenAi) = "good".into();
    h.state_mut().accounts.sign_in(Provider::OpenAi, &ctx);
    settle(&mut h);
    assert_eq!(h.state().accounts.key(Provider::OpenAi), Some("good"));
    assert!(
        typed(h.state_mut(), Provider::OpenAi).is_empty(),
        "the field is cleared"
    );
    assert!(has(&h, "Key kept in the keychain."));
    assert_eq!(
        h.state()
            .accounts
            .get(Provider::OpenAi)
            .models
            .as_ref()
            .map(Vec::len),
        Some(2),
        "the key's models are offered"
    );
    let shown = format!("{:?}", h.state().accounts.get(Provider::OpenAi));
    assert!(
        !shown.contains("good"),
        "an account never prints its key: {shown}"
    );

    // Choosing a model makes it the wizard's reader, signed in, unmeasured.
    let reader = ReaderModel::new(Provider::OpenAi, "model-a");
    h.state_mut().choose_reader(reader.clone());
    settle(&mut h);
    assert_eq!(h.state().config.reader, Some(reader.clone()));
    assert_eq!(h.state().wizard.evidence.reader, Some(reader.clone()));
    assert!(h.state().wizard.evidence.reader_signed_in);
    assert_eq!(h.state().wizard.reader_key.as_deref(), Some("good"));
    assert!(has(
        &h,
        "unmeasured: the gold set has not been scored with this reader"
    ));
    // The seeded workspace has no gold set, so scoring is not offered.
    assert!(has(&h, "The gold set cannot be read from this workspace"));

    // Signing out takes the key away from the wizard too.
    h.state_mut().accounts.sign_out(Provider::OpenAi);
    settle(&mut h);
    assert!(h.state().accounts.key(Provider::OpenAi).is_none());
    assert!(!h.state().wizard.evidence.reader_signed_in);
    assert!(h.state().wizard.reader_key.is_none());
}

#[test]
fn a_key_already_in_the_keychain_is_signed_in_at_launch() {
    let (dir, _runs) = seeded();
    let keys = MemoryKeys::default();
    keys.save(Provider::Google, "good").unwrap();
    let mut h = harness(app_with(
        dir.path(),
        keys,
        Some(ReaderModel::new(Provider::Google, "model-b")),
    ));
    settle(&mut h);
    assert!(h.state().accounts.get(Provider::Google).is_signed_in());
    assert!(h.state().wizard.evidence.reader_signed_in);
    h.state_mut().view = View::Models;
    settle(&mut h);
    assert!(has(&h, "Key kept in the keychain."));
    assert!(has(&h, "google:model-b"));
}

#[test]
fn a_paper_is_read_one_statement_at_a_time_and_a_review_is_recorded() {
    let (dir, _runs) = seeded();
    let ws = Workspace::new(dir.path());
    let cache = Cache::new(ws.cache_dir());
    let pmid = dr_core::Pmid::new(22028826).unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                dr_sources::pubtator::urls::export_biocjson(&[pmid], true),
            ),
            ARTICLE,
        )
        .unwrap();
    // The reading of the one statement this test asks about, cached under the
    // exact request the screen sends.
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
    let reader = ReaderModel::scored_default();
    cache
        .put(&reader.cache_key_for(&request, None), READING)
        .unwrap();

    let keys = MemoryKeys::default();
    keys.save(Provider::Anthropic, "sk-test").unwrap();
    let mut h = harness(app_with(dir.path(), keys, Some(reader.clone())));
    settle(&mut h);
    h.state_mut().view = View::Papers;
    h.state_mut().papers.pmid_text = "22028826".into();
    settle(&mut h);
    h.get_by_label("Open").click();
    settle(&mut h);
    assert_eq!(h.state().papers.statements, statements);
    assert!(has(&h, "candidate statement(s)"));
    assert!(has(&h, "Read with claude-opus-5-5"));

    let ctx = h.ctx.clone();
    h.state_mut()
        .papers
        .read(i, &ws, reader.clone(), Some("sk-test".into()), &ctx);
    settle(&mut h);
    assert!(
        has(&h, "the quote is in the article"),
        "the reading is shown verified"
    );
    assert!(has(&h, "1.20-fold"));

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
    assert!(
        ws.reviews_path().starts_with(ws.console_dir()),
        "reviews stay in the gitignored folder"
    );
}

#[test]
fn a_paper_cannot_be_read_without_a_signed_in_reader() {
    let (dir, _runs) = seeded();
    let mut h = harness(app_with(
        dir.path(),
        MemoryKeys::default(),
        Some(ReaderModel::new(Provider::OpenAi, "model-a")),
    ));
    settle(&mut h);
    h.state_mut().view = View::Papers;
    settle(&mut h);
    assert!(has(&h, "openai:model-a: not signed in"));
}

/// Scoring a reader from the console makes the command line's measurement
/// and writes its score where the wizard reads it. A one-row gold set, its
/// article and the reading all come from the cache.
#[test]
fn scoring_from_the_console_writes_a_score_the_wizard_then_reads() {
    let (dir, _runs) = seeded();
    let ws = Workspace::new(dir.path());
    // Row 5 of the real gold set: nabumetone on utrophin protein.
    // A Windows checkout has CRLF line endings.
    let full = std::fs::read_to_string(common::repo().join("bench/extract/effect_size_gold.yaml"))
        .unwrap()
        .replace("\r\n", "\n");
    let start = full.find("  - n: 5\n").unwrap();
    let end = full.find("  - n: 6\n").unwrap();
    let gold = format!("rows:\n{}", &full[start..end]);
    let gold_path = dir.path().join(dr_console::workspace::EXTRACTION_GOLD);
    std::fs::create_dir_all(gold_path.parent().unwrap()).unwrap();
    std::fs::write(&gold_path, gold).unwrap();

    let cache = Cache::new(ws.cache_dir());
    let pmid = dr_core::Pmid::new(22028826).unwrap();
    cache
        .put(
            &CacheKey::new(
                DbSource::PubTator,
                dr_sources::pubtator::urls::export_biocjson(&[pmid], true),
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
    let reader = ReaderModel::scored_default();
    cache
        .put(&reader.cache_key_for(&request, None), READING)
        .unwrap();

    let keys = MemoryKeys::default();
    keys.save(Provider::Anthropic, "sk-test").unwrap();
    let mut h = harness(app_with(dir.path(), keys, Some(reader.clone())));
    settle(&mut h);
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
    let (path, label) = result.trust.as_ref().unwrap();
    assert_eq!(path, &ws.reader_trust_path(&reader));
    assert!(label.contains("fewer than the 10"), "{label}");
    assert!(has(&h, "Written to"));

    // The wizard reads the score it wrote: measured, below the bar.
    let trust = ws.reading_trust(&reader).unwrap();
    assert!(!trust.admits());
    assert!(matches!(
        trust,
        dr_layer2::extract::ReadingTrust::Measured(_)
    ));
}

/// A keychain that refuses everything, as a locked or absent one does.
struct RefusingKeys;

impl KeyStore for RefusingKeys {
    fn load(&self, _: Provider) -> Result<Option<String>, String> {
        Err("no keychain service".into())
    }
    fn save(&self, _: Provider, _: &str) -> Result<(), String> {
        Err("no keychain service".into())
    }
    fn forget(&self, _: Provider) -> Result<(), String> {
        Err("no keychain service".into())
    }
}

#[test]
fn a_keychain_that_refuses_is_said_so_and_a_key_lasts_the_session() {
    let (dir, _runs) = seeded();
    let mut h = harness(ConsoleApp::with_accounts(
        Config {
            workspace: Some(dir.path().to_path_buf()),
            ..Config::default()
        },
        false,
        Accounts::new(Box::new(RefusingKeys), canned()),
    ));
    h.state_mut().view = View::Models;
    settle(&mut h);
    assert!(has(
        &h,
        "The keychain could not be read: no keychain service"
    ));

    let ctx = h.ctx.clone();
    h.state_mut().accounts.sign_in(Provider::Google, &ctx);
    settle(&mut h);
    assert!(has(&h, "Paste an API key first."));

    *typed(h.state_mut(), Provider::Google) = "good".into();
    h.state_mut().accounts.sign_in(Provider::Google, &ctx);
    settle(&mut h);
    assert_eq!(h.state().accounts.key(Provider::Google), Some("good"));
    assert!(has(&h, "Key held for this session only."));
    assert!(has(
        &h,
        "Signed in for this session only: the keychain refused the key"
    ));

    h.state_mut().accounts.sign_out(Provider::Google);
    settle(&mut h);
    assert!(h.state().accounts.key(Provider::Google).is_none());
    assert!(has(&h, "the keychain entry could not be removed"));
}

#[test]
fn the_evidence_step_shows_the_reader_its_score_and_the_cost() {
    let (dir, _runs) = seeded();
    let keys = MemoryKeys::default();
    keys.save(Provider::OpenAi, "good").unwrap();
    let reader = ReaderModel::new(Provider::OpenAi, "model-a");
    let mut h = harness(app_with(dir.path(), keys, Some(reader)));
    settle(&mut h);
    let ws = Workspace::new(dir.path());
    h.state_mut().wizard.workspace = Some(ws);
    h.state_mut().wizard.step = dr_console::wizard::Step::Evidence;
    h.state_mut().wizard.evidence.reading = dr_console::wizard::Choice::Skip;
    settle(&mut h);
    assert!(has(&h, "If not used: no paper is read by a model"));
    h.state_mut().wizard.evidence.reading = dr_console::wizard::Choice::Use;
    settle(&mut h);
    assert!(has(&h, "openai:model-a"));
    assert!(has(&h, "Sentences per paper"));
    assert!(has(&h, "billed to the ChatGPT (OpenAI) API account"));
    assert!(has(&h, "unmeasured: the gold set has not been scored"));
    h.get_by_label("Models…").click();
    settle(&mut h);
    assert!(matches!(h.state().view, View::Models));
}

/// Every outcome a reading can have is shown for what it is: a refusal by
/// verification, a model finding no effect size, and a reading that could
/// not be made at all.
#[test]
fn each_outcome_of_a_reading_is_shown_and_none_reads_as_another() {
    let (dir, runs) = seeded();
    let ws = Workspace::new(dir.path());
    let cache = Cache::new(ws.cache_dir());
    let pmid = dr_core::Pmid::new(22028826).unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                dr_sources::pubtator::urls::export_biocjson(&[pmid], true),
            ),
            ARTICLE,
        )
        .unwrap();
    let doc = dr_sources::bioc::parse_biocjson(ARTICLE).unwrap().remove(0);
    let statements = papers::statements(&doc);
    // One statement, read by three readers in turn: one whose cached answer
    // finds no effect size, one whose cached answer invents a quote, and one
    // with nothing cached and no key.
    let s0 = statements[0].clone();
    let reader = ReaderModel::scored_default();
    let inventive = ReaderModel::new(Provider::Anthropic, "claude-inventive");
    let unread = ReaderModel::new(Provider::Anthropic, "claude-uncached");
    let envelope = |proposal: serde_json::Value| {
        serde_json::json!({
            "content": [{"type": "text", "text": proposal.to_string()}],
            "stop_reason": "end_turn"
        })
        .to_string()
    };
    let refuse = |s: &papers::Statement| {
        serde_json::json!({
            "supports_effect_size": false, "agent": "", "agent_is_a_compound": false,
            "measured_entity": "", "measured_entity_is_the_gene_product": false,
            "magnitude": null, "magnitude_kind": "none", "direction": "not_stated",
            "measurand": "unspecified", "system": "", "condition": "", "quote": "",
            "rejection_reason": format!("rule 2: the number is not {}'s", s.chemical)
        })
    };
    let invented = serde_json::json!({
        "supports_effect_size": true, "agent": "nabumetone", "agent_is_a_compound": true,
        "measured_entity": "utrophin protein", "measured_entity_is_the_gene_product": true,
        "magnitude": 9.0, "magnitude_kind": "fold", "direction": "increase",
        "measurand": "protein", "system": "C2C12 myotubes", "condition": "",
        "quote": "nabumetone raised utrophin protein ninefold", "rejection_reason": ""
    });
    let key_for = |r: &ReaderModel, s: &papers::Statement| {
        let passage = &doc.passages[s.passage_index];
        r.cache_key_for(
            &dr_sources::anthropic::ExtractionRequest {
                pmid: 22028826,
                section: passage.section.as_str(),
                passage: &passage.text,
                chemical: &s.chemical,
                gene: &s.gene,
            },
            None,
        )
    };
    cache
        .put(&key_for(&reader, &s0), &envelope(refuse(&s0)))
        .unwrap();
    cache
        .put(&key_for(&inventive, &s0), &envelope(invented))
        .unwrap();

    let mut h = harness(app_with(
        dir.path(),
        MemoryKeys::default(),
        Some(reader.clone()),
    ));
    settle(&mut h);
    // Opened from a recorded run, the screen offers the papers that run cites.
    h.state_mut().open_run(runs.curated);
    settle(&mut h);
    h.state_mut().open_papers();
    settle(&mut h);
    let cited = h
        .state()
        .papers
        .cited
        .clone()
        .expect("the run's papers are listed");
    assert_eq!(cited.0, runs.curated);
    assert!(!cited.1.is_empty());
    assert!(has(&h, &format!("Run {} cites", runs.curated)));
    assert!(has(&h, "not signed in"));

    let ctx = h.ctx.clone();
    h.state_mut().papers.open(22028826, &ws, &ctx);
    settle(&mut h);
    h.state_mut()
        .papers
        .read(0, &ws, reader.clone(), None, &ctx);
    settle(&mut h);
    assert!(
        has(&h, "rule 2: the number is not"),
        "no effect size, with the model's reason"
    );
    h.state_mut().papers.read(0, &ws, inventive, None, &ctx);
    settle(&mut h);
    assert!(
        has(&h, "verification refused it"),
        "an invented quote is refused"
    );
    assert!(has(&h, "(checked against the article)"));
    h.state_mut().papers.read(0, &ws, unread, None, &ctx);
    settle(&mut h);
    assert!(
        has(&h, "could not read this"),
        "an uncached read with no key is an error, not a reading"
    );
    assert!(
        papers::describe(&dr_layer2::extract::ExtractionOutcome::NoEffectSize {
            reason: "r".into()
        })
        .starts_with("no effect size")
    );
}

/// A repeated run shows its reader on the review step and in its command.
#[test]
fn the_review_step_names_the_reader_and_the_command_carries_it() {
    let (dir, runs) = seeded();
    let keys = MemoryKeys::default();
    keys.save(Provider::OpenAi, "good").unwrap();
    let reader = ReaderModel::new(Provider::OpenAi, "model-a");
    let mut h = harness(app_with(dir.path(), keys, Some(reader)));
    settle(&mut h);
    h.state_mut().open_run(runs.curated);
    settle(&mut h);
    h.get_by_label("Run again with these inputs").click();
    settle(&mut h);
    assert_eq!(h.state().wizard.step, dr_console::wizard::Step::Review);
    h.state_mut().wizard.evidence.reading = dr_console::wizard::Choice::Use;
    h.state_mut().wizard.evidence.reader = Some(ReaderModel::new(Provider::OpenAi, "model-a"));
    settle(&mut h);
    assert!(has(&h, "openai:model-a, up to 3 sentence(s) per paper"));
    assert!(has(&h, "--extract --reader openai:model-a"));
}

/// A cached answer that names another paper, and a paper with no body
/// text, are each said for what they are.
#[test]
fn a_missing_paper_and_an_abstract_only_paper_are_said_so() {
    let (dir, _runs) = seeded();
    let ws = Workspace::new(dir.path());
    let cache = Cache::new(ws.cache_dir());
    let put = |pmid: u32, body: &str| {
        let p = dr_core::Pmid::new(pmid).unwrap();
        cache
            .put(
                &CacheKey::today(
                    DbSource::PubTator,
                    dr_sources::pubtator::urls::export_biocjson(&[p], true),
                ),
                body,
            )
            .unwrap();
    };
    put(1, ARTICLE);
    put(
        22028826,
        include_str!("../../layer2/tests/fixtures/pubtator_biocjson_abstract_22028826.json"),
    );
    let mut h = harness(app_with(dir.path(), MemoryKeys::default(), None));
    h.state_mut().view = View::Papers;
    settle(&mut h);
    assert!(has(&h, "none chosen"));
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

/// The Models screen says what is missing before a reader can be scored.
#[test]
fn a_reader_cannot_be_scored_signed_out_or_without_a_workspace() {
    let (dir, _runs) = seeded();
    let reader = ReaderModel::new(Provider::Google, "model-b");
    let mut h = harness(app_with(
        dir.path(),
        MemoryKeys::default(),
        Some(reader.clone()),
    ));
    h.state_mut().view = View::Models;
    settle(&mut h);
    assert!(has(&h, "Sign in to Gemini (Google) to score it."));

    let mut h = harness(ConsoleApp::with_accounts(
        Config {
            reader: Some(reader),
            ..Config::default()
        },
        false,
        Accounts::new(Box::new(MemoryKeys::default()), canned()),
    ));
    h.state_mut().view = View::Models;
    settle(&mut h);
    assert!(has(
        &h,
        "Choose a workspace to see this model's gold-set score."
    ));
}
