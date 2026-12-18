//! `D-058`: Engine L reads a free copy of a paper PubTator has no body text
//! for, only under `--free-copies`, and the funnel says what that route did.
//!
//! The cache is seeded with captured responses, so nothing here reaches the
//! network. PMID 22028826 is in PMC, so PubTator's real full-text export has a
//! body; this test stands in for a paper outside PMC by seeding PubTator's
//! real **abstract-only** export for it (`pubtator_biocjson_abstract_22028826.json`,
//! fetched without `&full=true`) under the full-text key. Everything else is
//! the response that source sent: Europe PMC's record and JATS full text,
//! Unpaywall's record, and `pdftotext`'s output for the PLOS ONE PDF Unpaywall
//! lists.

use dr_core::Pmid;
use dr_core::provenance::DbSource;
use dr_layer2::extract::{ExtractionRoute, read_pair};
use dr_sources::bioc::{GeneVocabulary, Section};
use dr_sources::free_copy::{self, ChemicalNames, FreeCopyReader, FreeCopyRoute, FreeCopyVerdict};
use dr_sources::pdftotext::PdfToText;
use dr_sources::unpaywall::{self, UnpaywallAccess, UnpaywallEmail};
use dr_sources::{Cache, CacheKey, Fetcher, europepmc, hgnc, pubtator};
use std::path::PathBuf;
use tempfile::TempDir;

const PMID: u32 = 22028826;
const DOI: &str = "10.1371/journal.pone.0026169";
const PDF: &str =
    "https://journals.plos.org/plosone/article/file?id=10.1371/journal.pone.0026169&type=printable";

fn sources_fixture(name: &str) -> String {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../sources/tests/fixtures")
            .join(name),
    )
    .unwrap()
}

fn own_fixture(name: &str) -> String {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap()
}

/// A fetcher over a seeded cache, and the guard that removes the cache's
/// directory when it drops.
fn seeded(name: &str) -> (TempDir, Fetcher) {
    let dir = tempfile::Builder::new()
        .prefix(&format!("dr-l2-free-{name}-"))
        .tempdir()
        .unwrap();
    let cache = Cache::new(dir.path());
    let pmid = Pmid::new(PMID).unwrap();
    let put = |k: CacheKey, body: String| {
        cache.put(&k, &body).unwrap();
    };
    put(
        CacheKey::today(
            DbSource::PubTator,
            pubtator::urls::export_biocjson(&[pmid], true),
        ),
        own_fixture("pubtator_biocjson_abstract_22028826.json"),
    );
    put(
        CacheKey::today(
            DbSource::Other("europepmc".into()),
            europepmc::urls::core_record(PMID),
        ),
        sources_fixture("europepmc_core_22028826.json"),
    );
    put(
        CacheKey::today(
            DbSource::Other("europepmc".into()),
            europepmc::urls::full_text_xml("PMC3197614"),
        ),
        sources_fixture("europepmc_fulltext_PMC3197614.xml"),
    );
    put(
        unpaywall::cache_key(DOI),
        sources_fixture("unpaywall_journal.pone.0026169.json"),
    );
    put(
        CacheKey::today(free_copy::text_source(), PDF),
        free_copy::cached_text_body(PDF, &sources_fixture("pdftotext_22028826.txt")),
    );
    (dir, Fetcher::new(cache).unwrap())
}

static ASKING: std::sync::LazyLock<dr_layer2::extract::Asking> =
    std::sync::LazyLock::new(|| dr_layer2::extract::Asking {
        topic: dr_survey::Topic {
            gene: "DMD".into(),
            names: vec!["DMD".into()],
            disease: None,
            scope: dr_survey::Scope::TitleOrAbstract,
        },
        genes: vec!["UTRN".into()],
    });

/// The paper as a compound-and-target search returns it: no PMCID, so PMC's
/// open-access store is not asked.
fn paper(pmid: Pmid) -> dr_layer2::extract::PairPaper {
    dr_layer2::extract::PairPaper {
        pmid,
        doi: Some(DOI.to_string()),
        pmcid: None,
        title: String::new(),
    }
}

fn utrn() -> GeneVocabulary {
    let doc = hgnc::parse_fetch(&sources_fixture("hgnc_fetch_utrn.json"))
        .unwrap()
        .remove(0);
    GeneVocabulary::new(
        doc.entrez_id.as_deref().and_then(|e| e.parse().ok()),
        std::iter::once(doc.symbol.clone())
            .chain(std::iter::once(doc.name.clone()))
            .chain(doc.prev_symbol.iter().cloned())
            .chain(doc.alias_symbol.iter().cloned()),
    )
}

fn nabumetone() -> ChemicalNames {
    let hits = pubtator::parse_entities(&sources_fixture("pubtator_autocomplete_nabumetone.json"))
        .unwrap();
    ChemicalNames::from_entity("nabumetone", &hits[0]).unwrap()
}

fn reader() -> FreeCopyRoute {
    FreeCopyRoute::On(FreeCopyReader {
        unpaywall: UnpaywallAccess::Configured(UnpaywallEmail::parse("a@b.example").unwrap()),
        pdf: PdfToText::default(),
        max_copies_tried: 3,
    })
}

#[tokio::test]
async fn a_paper_without_full_text_is_read_from_its_free_copy_when_the_route_is_on() {
    let (dir, fetcher) = seeded("on");
    let model = Fetcher::new(Cache::new(dir.path().join("model"))).unwrap();
    let free = reader();
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: &model,
        api_key: None,
        max_statements_per_paper: 2,
        free_copies: &free,
        figures: &dr_layer2::figure::FigureRoute::Off,
        tool: None,
        asking: Some(&ASKING),
    };
    let papers = [paper(Pmid::new(PMID).unwrap())];
    let r = read_pair(
        &fetcher,
        &route,
        &papers,
        "nabumetone",
        &nabumetone(),
        "UTRN",
        &utrn(),
    )
    .await;

    let fc = &r.free_copies;
    assert!(fc.route_on);
    assert_eq!(fc.papers_without_full_text, 1);
    assert_eq!(fc.read(), 1, "{:?}", fc.by_verdict);
    assert!(
        fc.statements_about_pair > 0,
        "the Results sentence is selected"
    );
    assert_eq!(r.statements_about_pair, fc.statements_about_pair);
    assert_eq!(r.selected.len(), r.statements_about_pair);
    assert!(
        r.selected
            .iter()
            .any(|s| s.sentence.starts_with("Results text: ")),
        "{:#?}",
        r.selected
    );
    for s in &r.selected {
        assert!(s.from_free_copy, "{s:?}");
    }
    assert!(
        r.selected.iter().any(|s| s.section == Section::Results),
        "{:#?}",
        r.selected
    );
    // No tool and no cached reading: every selected piece is unread,
    // which is not a claim that the paper has no effect size.
    assert_eq!(r.attempted, 0);
    assert!(r.unread > 0);
    assert_eq!(fetcher.traffic().live_fetches, 0, "{}", fetcher.traffic());
}

#[tokio::test]
async fn with_the_route_off_the_abstract_is_all_that_is_read() {
    let (dir, fetcher) = seeded("off");
    let model = Fetcher::new(Cache::new(dir.path().join("model"))).unwrap();
    let off = FreeCopyRoute::Off;
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: &model,
        api_key: None,
        max_statements_per_paper: 2,
        free_copies: &off,
        figures: &dr_layer2::figure::FigureRoute::Off,
        tool: None,
        asking: Some(&ASKING),
    };
    let papers = [paper(Pmid::new(PMID).unwrap())];
    let r = read_pair(
        &fetcher,
        &route,
        &papers,
        "nabumetone",
        &nabumetone(),
        "UTRN",
        &utrn(),
    )
    .await;

    assert!(!r.free_copies.route_on);
    assert_eq!(r.free_copies.papers_without_full_text, 0);
    assert!(r.free_copies.by_verdict.is_empty());
    assert_eq!(r.full_text_read, 1, "the abstract-only export, as before");
    // The abstract names both, and is all there is to select.
    assert!(r.statements_about_pair <= 1);
    assert!(r.selected.iter().all(|s| s.section == Section::Abstract));
}

#[tokio::test]
async fn without_unpaywall_a_paper_europe_pmc_lists_is_still_read_and_one_it_does_not_says_why() {
    let (dir, fetcher) = seeded("noconf");
    let model = Fetcher::new(Cache::new(dir.path().join("model"))).unwrap();
    // Europe PMC holds this paper's full text itself, so the copy is found
    // without asking Unpaywall.
    let free = FreeCopyRoute::On(FreeCopyReader {
        unpaywall: UnpaywallAccess::NotConfigured,
        pdf: PdfToText::default(),
        max_copies_tried: 3,
    });
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: &model,
        api_key: None,
        max_statements_per_paper: 2,
        free_copies: &free,
        figures: &dr_layer2::figure::FigureRoute::Off,
        tool: None,
        asking: Some(&ASKING),
    };
    let papers = [paper(Pmid::new(PMID).unwrap())];
    let r = read_pair(
        &fetcher,
        &route,
        &papers,
        "nabumetone",
        &nabumetone(),
        "UTRN",
        &utrn(),
    )
    .await;
    assert_eq!(r.free_copies.read(), 1, "{:?}", r.free_copies.by_verdict);
    assert!(
        !r.free_copies
            .by_verdict
            .contains_key(&FreeCopyVerdict::UnpaywallNotConfigured)
    );
}

#[tokio::test]
async fn a_pubtator_export_that_cannot_be_parsed_is_not_a_paper_without_full_text() {
    let (dir, fetcher) = seeded("unparsed");
    let pmid = Pmid::new(PMID).unwrap();
    Cache::new(dir.path())
        .put(
            &CacheKey::today(
                DbSource::PubTator,
                pubtator::urls::export_biocjson(&[pmid], true),
            ),
            "<html>Service temporarily unavailable</html>",
        )
        .unwrap();
    let model = Fetcher::new(Cache::new(dir.path().join("model"))).unwrap();
    let free = reader();
    let reader = dr_sources::reader::ReaderModel::scored_default();
    let trust = admitted(&reader);
    let route = ExtractionRoute::On {
        reader: &reader,
        trust: &trust,
        model: &model,
        api_key: None,
        max_statements_per_paper: 2,
        free_copies: &free,
        figures: &dr_layer2::figure::FigureRoute::Off,
        tool: None,
        asking: Some(&ASKING),
    };
    let papers = [paper(pmid)];
    let r = read_pair(
        &fetcher,
        &route,
        &papers,
        "nabumetone",
        &nabumetone(),
        "UTRN",
        &utrn(),
    )
    .await;
    assert_eq!(r.free_copies.pubtator_unavailable, 1);
    assert_eq!(
        r.free_copies.papers_without_full_text, 0,
        "whether PubTator has its full text is unknown"
    );
    assert!(
        r.free_copies.by_verdict.is_empty(),
        "not sent to the free-copy route"
    );
    assert_eq!(r.full_text_read, 0);
}

/// A trust that clears the bar, so a test of what a reading does once
/// admitted is not also a test of the gate (`D-081`).
fn admitted(reader: &dr_sources::reader::ReaderModel) -> dr_layer2::extract::ReadingTrust {
    dr_layer2::extract::ReadingTrust::measured(
        dr_layer2::extract::ReadingTrustScore {
            reader: reader.clone(),
            fingerprint: dr_layer2::extract::reading_fingerprint(reader).1,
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
