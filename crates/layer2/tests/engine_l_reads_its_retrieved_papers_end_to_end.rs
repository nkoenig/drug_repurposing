//! Engine L with the extraction route on, from relation retrieval to a Slot 2
//! fill, against a seeded cache and with no credential (`D-048`, `D-050`).
//!
//! The pair is nabumetone -> UTRN on PMID 22028826, the positive control
//! `D-046` measured: the body tags *mouse* utrophin and writes "utrophin", so
//! sentence selection only finds it through the HGNC record's approved name.
//! Every fixture under `tests/fixtures/utrn/` is a real cached response,
//! trimmed: the relation list to five rows, the article to its title and the
//! one RESULTS passage that states the protein result.
//!
//! The model reading is served from the cache, which is the free path an
//! `api_key: None` route takes. A reading that is not seeded is reported as
//! unread rather than as a literature without an effect size, and every test
//! asserts that nothing was fetched live.

use dr_core::evidence::{CuratedEvidence, Direction, Measurand};
use dr_core::gene::GeneRef;
use dr_core::ids::{Accession, Pmid};
use dr_core::provenance::DbSource;
use dr_layer2::extract::{ExtractionRoute, read_pair};
use dr_layer2::literature::{EngineLOutput, GeneVocabularyBasis, gene_vocabulary, run_engine_l};
use dr_sources::bioc::parse_biocjson;
use dr_sources::free_copy::{ChemicalNames, FreeCopyRoute};
use dr_sources::pubtator::{self, EntityId, Relation, RelationType};
use dr_sources::{Cache, CacheKey, Fetcher, anthropic, hgnc};
use serde_json::json;
use std::path::PathBuf;
use tempfile::TempDir;

const RELATIONS: &str = include_str!("fixtures/utrn/relations_utrn.json");
const SEARCH_NABUMETONE: &str = include_str!("fixtures/utrn/search_nabumetone_utrn.json");
const SEARCH_SMT_C1100: &str = include_str!("fixtures/utrn/search_smt_c1100_utrn.json");
const AUTOCOMPLETE_NABUMETONE: &str = include_str!("fixtures/utrn/autocomplete_nabumetone.json");
const HGNC_UTRN: &str = include_str!("fixtures/utrn/hgnc_utrn.json");
const ARTICLE: &str = include_str!("fixtures/utrn/biocjson_22028826_trimmed.json");
const READING: &str = include_str!("fixtures/utrn/reading_nabumetone_utrn.json");

const PMID: u32 = 22028826;

fn utrn() -> GeneRef {
    GeneRef::new(Accession::ncbi_gene(7402).unwrap(), "UTRN")
}

/// A path that does not exist yet, inside a directory removed with
/// everything under it when the returned guard drops.
fn scratch(name: &str) -> (TempDir, PathBuf) {
    let tmp = tempfile::Builder::new()
        .prefix(&format!("dr-layer2-{name}-"))
        .tempdir()
        .unwrap();
    let dir = tmp.path().join(name);
    (tmp, dir)
}

fn relation(source: &str) -> Relation {
    Relation {
        relation: RelationType::PositiveCorrelate,
        source: source.into(),
        target: "@GENE_UTRN".into(),
        publications: 1,
    }
}

fn put(cache: &Cache, source: DbSource, query: impl Into<String>, body: &str) {
    cache.put(&CacheKey::today(source, query), body).unwrap();
}

/// The request schema `dr_sources::anthropic` constrains a reading to.
///
/// Repeated here because the cache key is the whole request body and the
/// crate does not expose it. If this drifts from the client, the seeded
/// reading misses and the tests below fail on `sentences_unread`, which says
/// exactly that.
fn response_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "supports_effect_size", "agent", "agent_is_a_compound",
            "measured_entity", "measured_entity_is_the_gene_product",
            "magnitude", "magnitude_kind", "direction", "measurand",
            "system", "condition", "quote", "rejection_reason"
        ],
        "properties": {
            "supports_effect_size": { "type": "boolean" },
            "agent": { "type": "string" },
            "agent_is_a_compound": { "type": "boolean" },
            "measured_entity": { "type": "string" },
            "measured_entity_is_the_gene_product": { "type": "boolean" },
            "magnitude": { "anyOf": [{ "type": "number" }, { "type": "null" }] },
            "magnitude_kind": {
                "type": "string",
                "enum": ["fold", "percent_change", "residual_level",
                         "not_a_magnitude_of_change", "none"]
            },
            "direction": {
                "type": "string",
                "enum": ["increase", "decrease", "no_change", "not_stated"]
            },
            "measurand": {
                "type": "string",
                "enum": ["transcript", "protein", "transcript_and_protein",
                         "promoter_reporter", "activity", "not_a_gene_product",
                         "unspecified"]
            },
            "system": { "type": "string" },
            "condition": { "type": "string" },
            "quote": { "type": "string" },
            "rejection_reason": { "type": "string" }
        }
    })
}

/// The cache key the extraction client reads for one passage and one pair.
fn reading_key(chemical: &str, gene: &str) -> CacheKey {
    let doc = parse_biocjson(ARTICLE).unwrap().remove(0);
    let passage = doc
        .passages
        .iter()
        .find(|p| p.text.contains("1.2-fold increase in utrophin protein"))
        .expect("the trimmed article keeps the RESULTS passage");
    let user = format!(
        "PMID: {PMID}\nSection: {}\nCandidate chemical mention: {chemical}\nCandidate gene mention: {gene}\n\nPassage:\n{}",
        passage.section.as_str(),
        passage.text
    );
    let body = json!({
        "model": anthropic::MODEL,
        "max_tokens": 16_000,
        "system": anthropic::SYSTEM_PROMPT,
        "fallbacks": "default",
        "output_config": {
            "effort": "high",
            "format": { "type": "json_schema", "schema": response_schema() }
        },
        "messages": [{ "role": "user", "content": user }]
    });
    CacheKey::today(
        DbSource::Other("anthropic-extraction".into()),
        body.to_string(),
    )
}

/// Every retrieval Engine L makes for UTRN, seeded. The model reading is left
/// to each test.
fn seeded_cache(name: &str) -> (TempDir, Cache) {
    let (tmp, dir) = scratch(name);
    let cache = Cache::new(dir);
    put(
        &cache,
        DbSource::PubTator,
        pubtator::urls::relations(&EntityId::gene("UTRN"), None, None),
        RELATIONS,
    );
    put(
        &cache,
        DbSource::PubTator,
        pubtator::urls::search_relation(&relation("@CHEMICAL_Nabumetone"), None),
        SEARCH_NABUMETONE,
    );
    put(
        &cache,
        DbSource::PubTator,
        pubtator::urls::search_relation(&relation("@CHEMICAL_SMT_C1100"), None),
        SEARCH_SMT_C1100,
    );
    put(
        &cache,
        DbSource::Hgnc,
        hgnc::urls::fetch_symbol("UTRN"),
        HGNC_UTRN,
    );
    put(
        &cache,
        DbSource::PubTator,
        pubtator::urls::autocomplete("Nabumetone", 10),
        AUTOCOMPLETE_NABUMETONE,
    );
    // PubTator's answer for a name it cannot ground: an empty list.
    put(
        &cache,
        DbSource::PubTator,
        pubtator::urls::autocomplete("SMT C1100", 10),
        "[]",
    );
    put(
        &cache,
        DbSource::PubTator,
        pubtator::urls::export_biocjson(&[Pmid::new(PMID).unwrap()], true),
        ARTICLE,
    );
    (tmp, cache)
}

async fn run(fetcher: &Fetcher, route: &ExtractionRoute<'_>) -> EngineLOutput {
    let out = run_engine_l(
        fetcher,
        &utrn(),
        Direction::Up,
        CuratedEvidence::Admitted,
        route,
    )
    .await
    .unwrap();
    assert_eq!(
        fetcher.traffic().live_fetches,
        0,
        "every request must be served from the seeded cache"
    );
    out
}

#[tokio::test]
async fn a_cached_reading_of_a_retrieved_paper_fills_slot_two_and_the_funnel_says_how() {
    let (_tmp, cache) = seeded_cache("engine-l-reading");
    cache
        .put(&reading_key("Nabumetone", "UTRN"), READING)
        .unwrap();
    let fetcher = Fetcher::new(cache).unwrap();
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: &fetcher,
        api_key: None,
        max_statements_per_paper: 4,
        free_copies: &FreeCopyRoute::Off,
        figures: &dr_layer2::figure::FigureRoute::Off,
    };

    let out = run(&fetcher, &route).await;

    // The direction filter drops melatonin (negative_correlate), the disease
    // and gene partners are not compounds, and SMT C1100 does not resolve to a
    // MeSH id, so it is skipped rather than matched by its name (invariant 7).
    let f = &out.funnel;
    assert!(
        matches!(&f.vocabulary, GeneVocabularyBasis::HgncRecord { symbol, .. } if symbol == "UTRN"),
        "{:?}",
        f.vocabulary
    );
    assert_eq!(f.compounds_considered, 2);
    assert_eq!(f.compounds_unresolved, 1);
    assert_eq!(f.papers_read, 1);
    assert_eq!(f.statements_about_a_pair, 1);
    assert_eq!(f.sentences_attempted, 1);
    assert_eq!(f.sentences_unread, 0);
    assert_eq!(f.readings_verified, 1);
    assert!(f.refused_by_rule.is_empty());
    assert_eq!(f.why_no_reading(), None);
    assert!(f.zero_is_about_the_literature());

    let nab = out
        .hits
        .iter()
        .find(|h| h.compound == "Nabumetone")
        .expect("nabumetone is retrieved");
    let eff = nab
        .measured_effect
        .as_ref()
        .expect("the verified reading fills Slot 2");
    assert_eq!(eff.measurand(), &Measurand::Protein);
    assert_eq!(eff.direction(), Direction::Up);
    assert!((eff.log2_fold_change() - 1.2_f64.log2()).abs() < 1e-9);
    assert!(nab.isoform_resolved);
    assert!(
        nab.isoform_note
            .contains("extracted and verified against the article"),
        "{}",
        nab.isoform_note
    );

    // Retrieved, never read, never filled: a paper that names it is not an
    // effect size for it.
    let smt = out
        .hits
        .iter()
        .find(|h| h.compound == "SMT C1100")
        .expect("SMT C1100 is still a retrieval hit");
    assert!(smt.measured_effect.is_none());
    assert_eq!(out.hits.len(), 2);
    assert!(out.hits.iter().all(|h| h.compound != "Melatonin"));
}

/// `D-081`: the same verified reading, from a reader the gold set has not
/// measured, is reported and fills nothing; and a score that misses the bar
/// is no better than none.
#[tokio::test]
async fn a_reading_from_an_unmeasured_reader_is_reported_and_fills_nothing() {
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let mut below = dr_layer2::extract::ReadingTrustScore {
        reader: reader.clone(),
        fingerprint: reader.fingerprint(),
        gold_sha256: dr_layer2::extract::GOLD_SET_SHA256.into(),
        gold_rows: 40,
        attempted: 40,
        proposed: 11,
        agreed: 6,
        agreed_on_alternate: 3,
        false_positives: 1,
        wrong_measurand: 0,
        scored_on: "2026-11-06".parse().unwrap(),
        readings_from: None,
    };
    let one_false_positive =
        dr_layer2::extract::ReadingTrust::measured(below.clone(), &reader).unwrap();
    below.false_positives = 0;
    below.proposed = 9;
    let too_few = dr_layer2::extract::ReadingTrust::measured(below, &reader).unwrap();
    for trust in [
        dr_layer2::extract::ReadingTrust::Unmeasured,
        one_false_positive,
        too_few,
    ] {
        assert!(!trust.admits(), "{}", trust.label());
        let (_tmp, cache) = seeded_cache("engine-l-unmeasured");
        cache
            .put(&reading_key("Nabumetone", "UTRN"), READING)
            .unwrap();
        let fetcher = Fetcher::new(cache).unwrap();
        let route = ExtractionRoute::On {
            reader: &reader,
            trust: &trust,
            model: &fetcher,
            api_key: None,
            max_statements_per_paper: 4,
            free_copies: &FreeCopyRoute::Off,
            figures: &dr_layer2::figure::FigureRoute::Off,
        };
        let out = run(&fetcher, &route).await;
        let f = &out.funnel;
        assert_eq!(
            f.readings_verified, 1,
            "the reading was still read and verified"
        );
        assert_eq!(f.readings_not_admitted, 1);
        assert_eq!(f.reader.as_deref(), Some(reader.to_string().as_str()));
        assert!(
            f.why_no_reading()
                .is_some_and(|w| w.contains("none fills Slot 2")),
            "{:?}",
            f.why_no_reading()
        );
        let nab = out
            .hits
            .iter()
            .find(|h| h.compound == "Nabumetone")
            .unwrap();
        assert!(nab.measured_effect.is_none(), "{}", trust.label());
    }
}

/// A score is the reader's only under the request it was taken with.
#[test]
fn a_trust_score_for_another_reader_or_request_is_refused() {
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let score = dr_layer2::extract::ReadingTrustScore {
        reader: reader.clone(),
        fingerprint: reader.fingerprint(),
        gold_sha256: dr_layer2::extract::GOLD_SET_SHA256.into(),
        gold_rows: 40,
        attempted: 40,
        proposed: 11,
        agreed: 6,
        agreed_on_alternate: 3,
        false_positives: 0,
        wrong_measurand: 0,
        scored_on: "2026-11-06".parse().unwrap(),
        readings_from: None,
    };
    let other =
        dr_sources::reader::ReaderModel::new(dr_sources::reader::Provider::OpenAi, "gpt-test");
    assert!(matches!(
        dr_layer2::extract::ReadingTrust::measured(score.clone(), &other),
        Err(dr_layer2::extract::ReadingTrustError::AnotherReader { .. })
    ));
    let mut stale = score;
    stale.fingerprint = "an earlier prompt".into();
    assert!(matches!(
        dr_layer2::extract::ReadingTrust::measured(stale, &reader),
        Err(dr_layer2::extract::ReadingTrustError::Stale { .. })
    ));
}

#[tokio::test]
async fn a_sentence_with_no_cached_reading_and_no_key_is_unread_not_empty() {
    let (_tmp, cache) = seeded_cache("engine-l-unread");
    let fetcher = Fetcher::new(cache).unwrap();
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: &fetcher,
        api_key: None,
        max_statements_per_paper: 4,
        free_copies: &FreeCopyRoute::Off,
        figures: &dr_layer2::figure::FigureRoute::Off,
    };

    let out = run(&fetcher, &route).await;

    let f = &out.funnel;
    assert_eq!(f.statements_about_a_pair, 1);
    assert_eq!(f.sentences_attempted, 0);
    assert_eq!(f.sentences_unread, 1);
    assert_eq!(f.readings_verified, 0);
    assert!(!f.zero_is_about_the_literature());
    let why = f.why_no_reading().unwrap();
    assert!(why.contains("missing credential"), "{why}");
    assert!(
        out.hits.iter().all(|h| h.measured_effect.is_none()),
        "an unread sentence must not fill Slot 2"
    );
}

#[tokio::test]
async fn a_reading_whose_quote_the_article_does_not_carry_is_refused_by_name() {
    let (_tmp, cache) = seeded_cache("engine-l-refused");
    // The real reading with its quote paraphrased: the model's word against
    // the article's, which is the one check verification makes against text.
    let paraphrased = READING.replace(
        "nabumetone treatment resulted in a 1.2-fold increase in utrophin protein",
        "nabumetone raised utrophin protein 1.2-fold",
    );
    assert_ne!(paraphrased, READING);
    cache
        .put(&reading_key("Nabumetone", "UTRN"), &paraphrased)
        .unwrap();
    let fetcher = Fetcher::new(cache).unwrap();
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: &fetcher,
        api_key: None,
        max_statements_per_paper: 4,
        free_copies: &FreeCopyRoute::Off,
        figures: &dr_layer2::figure::FigureRoute::Off,
    };

    let out = run(&fetcher, &route).await;

    let f = &out.funnel;
    assert_eq!(f.sentences_attempted, 1);
    assert_eq!(f.readings_verified, 0);
    assert_eq!(
        f.refused_by_rule
            .get("quote is not in the retrieved article"),
        Some(&1)
    );
    assert_eq!(
        f.why_no_reading().unwrap(),
        "1 sentence(s) were read and every one was refused"
    );
    assert!(out.hits.iter().all(|h| h.measured_effect.is_none()));
}

#[tokio::test]
async fn a_model_that_finds_no_effect_size_is_neither_a_reading_nor_a_rule_refusal() {
    let (_tmp, cache) = seeded_cache("engine-l-no-effect");
    // The real reading with the model's verdict turned to a refusal.
    let declined = READING.replace(
        r#"supports_effect_size\":true"#,
        r#"supports_effect_size\":false"#,
    );
    assert_ne!(declined, READING);
    cache
        .put(&reading_key("Nabumetone", "UTRN"), &declined)
        .unwrap();
    let fetcher = Fetcher::new(cache).unwrap();
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: &fetcher,
        api_key: None,
        max_statements_per_paper: 4,
        free_copies: &FreeCopyRoute::Off,
        figures: &dr_layer2::figure::FigureRoute::Off,
    };

    let out = run(&fetcher, &route).await;
    let f = &out.funnel;
    assert_eq!(f.sentences_attempted, 1);
    assert_eq!(f.sentences_unread, 0);
    assert_eq!(f.readings_verified, 0);
    // The expected answer for most candidates, and no rule decided it.
    assert!(f.refused_by_rule.is_empty());
    assert!(out.hits.iter().all(|h| h.measured_effect.is_none()));
}

#[tokio::test]
async fn the_route_off_reads_nothing_and_says_so() {
    let (_tmp, cache) = seeded_cache("engine-l-off");
    let fetcher = Fetcher::new(cache).unwrap();
    let out = run(&fetcher, &ExtractionRoute::Off).await;
    assert!(!out.funnel.was_run());
    assert_eq!(
        out.funnel.why_no_reading().unwrap(),
        "the extraction route was off"
    );
    assert_eq!(out.hits.len(), 2);
    assert!(out.hits.iter().all(|h| h.measured_effect.is_none()));
}

#[tokio::test]
async fn the_per_paper_cap_bounds_what_is_put_to_the_model() {
    let (_tmp, cache) = seeded_cache("engine-l-cap");
    cache
        .put(&reading_key("Nabumetone", "UTRN"), READING)
        .unwrap();
    let fetcher = Fetcher::new(cache).unwrap();
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: &fetcher,
        api_key: None,
        max_statements_per_paper: 0,
        free_copies: &FreeCopyRoute::Off,
        figures: &dr_layer2::figure::FigureRoute::Off,
    };
    let out = run(&fetcher, &route).await;
    // Selected and counted, but a cap of zero sends nothing.
    assert_eq!(out.funnel.statements_about_a_pair, 1);
    assert_eq!(out.funnel.sentences_attempted, 0);
    assert_eq!(out.funnel.sentences_unread, 0);
}

#[tokio::test]
async fn read_pair_skips_a_paper_it_cannot_fetch_or_parse_or_find() {
    let (_tmp, dir) = scratch("read-pair-misses");
    let cache = Cache::new(dir);
    let unreadable = Pmid::new(11111111).unwrap();
    let unparseable = Pmid::new(22222222).unwrap();
    let elsewhere = Pmid::new(33333333).unwrap();
    // A directory where the cache file should be: the cache read errors, so
    // this exercises a failed fetch without touching the network.
    std::fs::create_dir_all(cache.path_for(&CacheKey::today(
        DbSource::PubTator,
        pubtator::urls::export_biocjson(&[unreadable], true),
    )))
    .unwrap();
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::export_biocjson(&[unparseable], true),
            ),
            "<html>Service Unavailable</html>",
        )
        .unwrap();
    // A well-formed export whose only document is a different paper.
    cache
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::export_biocjson(&[elsewhere], true),
            ),
            ARTICLE,
        )
        .unwrap();
    put(
        &cache,
        DbSource::Hgnc,
        hgnc::urls::fetch_symbol("UTRN"),
        HGNC_UTRN,
    );
    let fetcher = Fetcher::new(cache).unwrap();
    let (vocab, _) = gene_vocabulary(&fetcher, &utrn()).await;
    let nabumetone = ChemicalNames::new("MESH:D000077430", ["Nabumetone".to_string()]);
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: &fetcher,
        api_key: None,
        max_statements_per_paper: 4,
        free_copies: &FreeCopyRoute::Off,
        figures: &dr_layer2::figure::FigureRoute::Off,
    };

    let r = read_pair(
        &fetcher,
        &route,
        &[(unreadable, None), (unparseable, None), (elsewhere, None)],
        "Nabumetone",
        &nabumetone,
        "UTRN",
        &vocab,
    )
    .await;
    assert_eq!(r.full_text_read, 0);
    assert_eq!(r.attempted + r.unread, 0);
    assert!(r.readings.is_empty());

    // With the route off nothing is fetched at all.
    let off = read_pair(
        &fetcher,
        &ExtractionRoute::Off,
        &[(elsewhere, None)],
        "Nabumetone",
        &nabumetone,
        "UTRN",
        &vocab,
    )
    .await;
    assert_eq!(off.full_text_read, 0);
    assert_eq!(fetcher.traffic().live_fetches, 0);
}

/// A trust that clears the bar, so a test of what a reading does once
/// admitted is not also a test of the gate (`D-081`).
fn admitted(reader: &dr_sources::reader::ReaderModel) -> dr_layer2::extract::ReadingTrust {
    dr_layer2::extract::ReadingTrust::measured(
        dr_layer2::extract::ReadingTrustScore {
            reader: reader.clone(),
            fingerprint: reader.fingerprint(),
            gold_sha256: dr_layer2::extract::GOLD_SET_SHA256.into(),
            gold_rows: 40,
            attempted: 40,
            proposed: 11,
            agreed: 6,
            agreed_on_alternate: 3,
            false_positives: 0,
            wrong_measurand: 0,
            scored_on: "2026-11-06".parse().unwrap(),
            readings_from: None,
        },
        reader,
    )
    .unwrap()
}
