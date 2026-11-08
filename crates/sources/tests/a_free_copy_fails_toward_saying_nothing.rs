//! The free-copy route's failure directions: a section it cannot place
//! reports nothing, a response it cannot trust is neither cached nor read as
//! "no open copy", the Unpaywall contact address reaches Unpaywall only, and a
//! download goes nowhere an index or a redirect points it unless that is a
//! public `https` host.
//!
//! Captured fixtures are the ones `a_free_copy_names_itself_and_never_passes_for_the_tagger.rs`
//! describes. Text written inline here is written to exercise one rule and is
//! labelled as such; transport tests run against servers on 127.0.0.1.

use dr_core::Pmid;
use dr_core::provenance::DbSource;
use dr_sources::bioc::{AnnotationKind, GeneVocabulary, Section};
use dr_sources::europepmc;
use dr_sources::free_copy::{
    self, ChemicalNames, CopyFailure, CopyFormat, CopyIndex, CopyVersion, EuropePmcLookup,
    FreeCopyCitation, FreeCopyReader, FreeCopyVerdict, PaperIdentity, jats, sections,
};
use dr_sources::http::{FetchError, RetryPolicy, refusal_of_host, refusal_to_download, scrub};
use dr_sources::pdftotext::PdfToText;
use dr_sources::unpaywall::{self, UnpaywallAccess, UnpaywallEmail, UnpaywallLookup};
use dr_sources::{Cache, CacheKey, Fetcher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const SECRET: &str = "someone@example.org";
const PLOS_DOI: &str = "10.1371/journal.pone.0026169";
const PLOS_PDF: &str =
    "https://journals.plos.org/plosone/article/file?id=10.1371/journal.pone.0026169&type=printable";

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap_or_else(|e| panic!("fixture {name}: {e}"))
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dr-fc-fail-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn pmid(n: u32) -> Pmid {
    Pmid::new(n).unwrap()
}

fn configured() -> UnpaywallAccess {
    UnpaywallAccess::Configured(UnpaywallEmail::parse(SECRET).unwrap())
}

fn europepmc_source() -> DbSource {
    DbSource::Other("europepmc".into())
}

/// Serves one canned response to every request and counts the requests.
/// `headers` is inserted verbatim, each line ending `\r\n`.
async fn serve(status: &'static str, headers: String, body: String) -> (String, Arc<AtomicUsize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            counter.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await;
            let resp = format!(
                "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
        }
    });
    (format!("http://{addr}"), hits)
}

fn fetcher(dir: &Path) -> Fetcher {
    Fetcher::with_retry_policy(Cache::new(dir), RetryPolicy::none()).unwrap()
}

// --- Sections in PDF text ------------------------------------------------------
//
// Each text below is written for the rule it tests: a Results paragraph that
// is this paper's result, then the construct under test carrying a number
// that must not be admitted.

const RESULTS: &str =
    "Results\nNabumetone raised utrophin mRNA 1.5-fold in C2C12 cells treated for 24 hours.\n\n";
const BORROWED: &str =
    "Smith et al. reported a 4.2-fold increase in utrophin in mice given another drug.";

fn placed(text: &str, needle: &str) -> Section {
    sections::split(text)
        .into_iter()
        .find(|(_, t)| t.contains(needle))
        .map(|(s, _)| s)
        .unwrap_or_else(|| panic!("{needle:?} not placed in {:?}", sections::split(text)))
}

#[test]
fn every_spelling_of_a_closing_heading_ends_results() {
    for h in [
        "4. Discussion and conclusions",
        "Discussion and Conclusion",
        "D ISCUSSION",
        "DISCUSSION AND CONCLUSIONS",
        "Discussions",
        "Comment",
        "Conclusions and Perspectives",
        "Limitations",
    ] {
        let text = format!("{RESULTS}{h}\n{BORROWED}\n");
        let s = placed(&text, "4.2-fold");
        assert!(!s.reports_a_measured_result(), "{h:?} left {s:?}");
        assert_eq!(placed(&text, "1.5-fold"), Section::Results, "{h:?}");
    }
}

#[test]
fn a_heading_run_into_its_first_sentence_ends_results() {
    for text in [
        format!("{RESULTS}Discussion {BORROWED}\n"),
        format!("{RESULTS}D ISCUSSION {BORROWED}\n"),
        format!("{RESULTS}4. DISCUSSION {BORROWED}\n"),
        // No blank line between the results paragraph and the heading.
        format!("{}\nDiscussion {BORROWED}\n", RESULTS.trim_end()),
    ] {
        let s = placed(&text, "4.2-fold");
        assert!(!s.reports_a_measured_result(), "{text:?} left {s:?}");
        assert_eq!(placed(&text, "1.5-fold"), Section::Results);
    }
}

#[test]
fn a_heading_the_splitter_does_not_know_ends_results_when_it_reads_as_a_section() {
    for h in [
        "Overview",
        "CLINICAL RELEVANCE",
        "Study limitations",
        "Perspectives and Future Directions",
    ] {
        let text = format!("{RESULTS}{h}\n{BORROWED}\n");
        let s = placed(&text, "4.2-fold");
        assert!(!s.reports_a_measured_result(), "{h:?} left {s:?}");
    }
    // A section number past the Results heading's own is the next section.
    let text = format!(
        "3. Results\nNabumetone raised utrophin mRNA 1.5-fold in C2C12 cells.\n\n\
         4. Clinical Relevance\n{BORROWED}\n"
    );
    assert!(!placed(&text, "4.2-fold").reports_a_measured_result());
}

#[test]
fn a_results_subsection_stays_results() {
    let sub = "C2C12 cells treated with nabumetone showed a 1.2-fold rise in utrophin protein.";
    for text in [
        format!("{RESULTS}Nabumetone Raises Utrophin Protein\n{sub}\n"),
        format!(
            "3. Results\nNabumetone raised utrophin mRNA 1.5-fold in C2C12 cells.\n\n\
             3.2. Nabumetone Raises Utrophin Protein\n{sub}\n"
        ),
    ] {
        assert_eq!(placed(&text, "1.2-fold"), Section::Results, "{text:?}");
    }
}

#[test]
fn a_legend_split_by_a_blank_line_stays_a_legend() {
    let text = format!(
        "{RESULTS}Figure 2. Nabumetone raises utrophin. (A) Western blot of C2C12 lysates.\n\n\
         (B) Quantification showed a 2.4-fold increase in utrophin protein.\n\n\
         Data are mean ± SEM of three experiments with a 1.9-fold maximum.\n\n\
         C2C12 cells treated with nabumetone for four days showed a 1.3-fold rise in utrophin.\n"
    );
    assert_eq!(placed(&text, "2.4-fold"), Section::FreeCopyLegend);
    assert_eq!(placed(&text, "1.9-fold"), Section::FreeCopyLegend);
    assert_eq!(
        placed(&text, "1.3-fold"),
        Section::Results,
        "the body resumes"
    );
}

#[test]
fn every_spelling_of_a_legend_start_is_a_legend() {
    for line in [
        "Figure 2 – Nabumetone raised utrophin 2.4-fold in C2C12 cells.",
        "Figure 2—Nabumetone raised utrophin 2.4-fold in C2C12 cells.",
        "Figure 2—figure supplement 1. Nabumetone raised utrophin 2.4-fold.",
        "Fig. 2 nabumetone raised utrophin 2.4-fold in C2C12 cells.",
    ] {
        assert!(sections::starts_a_legend(line), "{line}");
        let text = format!("{RESULTS}{line}\n");
        assert_eq!(placed(&text, "2.4-fold"), Section::FreeCopyLegend, "{line}");
    }
    // A sentence citing a figure is still a sentence.
    for line in [
        "Fig. 5B–C, nabumetone treatment resulted",
        "Figure 2B shows the response",
        "Fig. 4 for the dose response",
        "Figure 2-4 show the dose response",
        "Fig. 3 and Table 3). These included",
    ] {
        assert!(!sections::starts_a_legend(line), "{line}");
    }
}

#[test]
fn a_table_body_after_its_caption_is_not_results() {
    let text = format!(
        "{RESULTS}Table 1. Utrophin expression after treatment.\n\n\
         Nabumetone 25 uM utrophin A mRNA fold change 1.8 0.2 3 0.01\n\
         Chrysin 0.5 uM utrophin A mRNA fold change 1.5 0.1 3 0.02\n"
    );
    assert_eq!(placed(&text, "Chrysin"), Section::FreeCopyLegend);
}

#[test]
fn a_summary_in_the_body_is_not_the_abstract() {
    let text = "Introduction\nUtrophin is a paralog of dystrophin studied in many labs.\n\n\
                Summary\nThese data show a 3-fold rise in utrophin with nabumetone in every model.\n";
    assert!(!placed(text, "3-fold").reports_a_measured_result());
    // Before the body, a paper's only `Summary` is its abstract.
    let text = "Summary\nNabumetone raised utrophin 2-fold in C2C12 cells and in mdx mice.\n\n\
                Introduction\nUtrophin is a paralog of dystrophin.\n";
    assert_eq!(placed(text, "2-fold"), Section::Abstract);
}

#[test]
fn an_abstract_that_runs_into_the_introduction_is_bounded() {
    let mut text = String::from("Abstract\nNabumetone raised utrophin 2-fold in C2C12 cells.\n");
    // Distinct lines: a line repeated on every page is a running head.
    for i in 0..30 {
        text.push_str(&format!(
            "the abstract goes on at length about utrophin and paralog number {i}\n"
        ));
    }
    text.push_str(
        "Utrophin was raised 3-fold in another laboratory's study of a different drug.\n",
    );
    assert_eq!(placed(&text, "2-fold"), Section::Abstract);
    assert!(!placed(&text, "3-fold").reports_a_measured_result());
}

// --- Sections in JATS ----------------------------------------------------------

#[test]
fn jats_markup_inside_results_that_is_not_results_is_not_admitted() {
    // Written for these rules: a nested Discussion, a bare table, a boxed
    // sidebar with a caption, and Summaries nested and at the top level.
    let xml = r#"<article><front><article-meta><title-group><article-title>T</article-title></title-group></article-meta></front><body><sec sec-type="results"><title>Results</title><p>X raised G 1.5-fold.</p><sec><title>Discussion</title><p>Others saw 4.2-fold.</p></sec><sec><title>Sub</title><p>More 2.2-fold.</p></sec><table><tr><td>Drug X 3.3-fold</td></tr></table><boxed-text><caption><p>Box 5.5-fold</p></caption><p>Box body 6.6-fold</p></boxed-text><sec><title>Summary</title><p>Nested summary 7.7-fold.</p></sec></sec><sec><title>Summary</title><p>Body summary 8.8-fold.</p></sec></body></article>"#;
    let got = jats::split(xml);
    let find = |needle: &str| {
        got.iter()
            .find(|(_, t)| t.contains(needle))
            .map(|(s, _)| s.clone())
            .unwrap_or_else(|| panic!("{needle} missing from {got:?}"))
    };
    assert_eq!(find("1.5-fold"), Section::Results);
    assert_eq!(find("2.2-fold"), Section::Results, "a subsection inherits");
    for n in [
        "4.2-fold", "3.3-fold", "5.5-fold", "6.6-fold", "7.7-fold", "8.8-fold",
    ] {
        assert!(!find(n).reports_a_measured_result(), "{n}: {:?}", find(n));
    }
    assert_eq!(find("3.3-fold"), Section::FreeCopyLegend);
    assert_eq!(find("5.5-fold"), Section::FreeCopyLegend);
}

// --- The Unpaywall address goes to Unpaywall only ------------------------------

#[tokio::test]
async fn an_unpaywall_redirect_is_not_followed_and_nothing_is_cached() {
    let (elsewhere, elsewhere_hits) = serve(
        "200 OK",
        String::new(),
        fixture("unpaywall_journal.pone.0026169.json"),
    )
    .await;
    let (root, _) = serve(
        "302 Found",
        format!("location: {elsewhere}/steal\r\n"),
        String::new(),
    )
    .await;
    let dir = scratch("redirect");
    let f = fetcher(&dir);
    let got = unpaywall::lookup_at(&f, &root, &configured(), Some(PLOS_DOI)).await;
    assert!(
        matches!(got, UnpaywallLookup::Unavailable { .. }),
        "{got:?}"
    );
    assert_eq!(
        elsewhere_hits.load(Ordering::SeqCst),
        0,
        "the redirect was followed"
    );
    assert!(
        !Cache::new(&dir)
            .path_for(&unpaywall::cache_key(PLOS_DOI))
            .exists()
    );
    let shown = format!("{got:?}");
    assert!(!shown.contains("someone"), "{shown}");
    assert!(
        f.failures()
            .entries()
            .iter()
            .all(|e| !e.url.contains("someone"))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_redirect_on_a_private_request_is_unavailable() {
    let (root, _) = serve(
        "301 Moved Permanently",
        "location: https://example.org/\r\n".into(),
        String::new(),
    )
    .await;
    let dir = scratch("private-3xx");
    let f = fetcher(&dir);
    let key = unpaywall::cache_key("10.1/x");
    let url = format!("{root}/v2/10.1/x?email={}", urlencoding::encode(SECRET));
    let err = f
        .get_keyed_privately(&key, &url, SECRET, &|_| Ok(()))
        .await
        .unwrap_err();
    assert!(matches!(err, FetchError::Unavailable { .. }), "{err}");
    assert!(!err.to_string().contains("someone"), "{err}");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_failed_private_request_names_no_address_in_any_branch() {
    let dir = scratch("private-fail");
    let f = fetcher(&dir);
    let key = unpaywall::cache_key("10.1/x");
    let refused = format!("http://127.0.0.1:1/v2/10.1/x?email={SECRET}");
    let not_a_url = format!("http://[::1/v2/10.1/x?email={SECRET}");
    for (url, want_unavailable) in [(refused, true), (not_a_url, false)] {
        let err = f
            .get_keyed_privately(&key, &url, SECRET, &|_| Ok(()))
            .await
            .unwrap_err();
        if want_unavailable {
            assert!(matches!(err, FetchError::Unavailable { .. }), "{err}");
        } else {
            assert!(matches!(err, FetchError::Http(_)), "{err}");
        }
        for shown in [err.to_string(), format!("{err:?}")] {
            assert!(!shown.contains("someone"), "{shown}");
            assert!(!shown.contains("example.org"), "{shown}");
        }
    }
    assert!(
        f.failures()
            .entries()
            .iter()
            .all(|e| !e.url.contains("someone"))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn every_spelling_of_the_address_is_scrubbed() {
    let body = format!(
        r#"{{"a":"{SECRET}","b":"SOMEONE@EXAMPLE.ORG","c":"someone%40example.org","d":"someone@example.org","e":"someone&#64;example.org"}}"#
    );
    let clean = scrub(&body, SECRET);
    assert!(!clean.to_ascii_lowercase().contains("someone"), "{clean}");
    assert_eq!(clean.matches("<redacted>").count(), 5, "{clean}");
}

#[tokio::test]
async fn a_200_that_is_not_unpaywalls_record_for_the_doi_is_unavailable_and_not_cached() {
    let other = fixture("unpaywall_j.ejphar.2022.175234.json");
    for body in [
        "{}".to_string(),
        r#"{"HTTP_status_code": 404, "error": true, "message": "not found"}"#.to_string(),
        other,
    ] {
        let (root, _) = serve("200 OK", String::new(), body.clone()).await;
        let dir = scratch("upw-malformed");
        let f = fetcher(&dir);
        let got = unpaywall::lookup_at(&f, &root, &configured(), Some(PLOS_DOI)).await;
        assert!(
            matches!(got, UnpaywallLookup::Unavailable { .. }),
            "{body}: {got:?}"
        );
        assert!(
            !Cache::new(&dir)
                .path_for(&unpaywall::cache_key(PLOS_DOI))
                .exists(),
            "{body} was cached"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

// --- Europe PMC ----------------------------------------------------------------

#[tokio::test]
async fn a_europe_pmc_body_that_is_not_a_result_list_is_unavailable_not_no_record() {
    // From the cache: a body stored before this check existed.
    let dir = scratch("epmc-empty");
    let key = CacheKey::today(europepmc_source(), europepmc::urls::core_record(22028826));
    Cache::new(&dir).put(&key, "{}").unwrap();
    let got = free_copy::europepmc_lookup(&fetcher(&dir), pmid(22028826)).await;
    assert!(
        matches!(got, EuropePmcLookup::Unavailable { .. }),
        "{got:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);

    // From the host: refused before it is cached.
    let (root, _) = serve("200 OK", String::new(), r#"{"errCode":500}"#.into()).await;
    let dir = scratch("epmc-live");
    let f = fetcher(&dir);
    let key = CacheKey::today(europepmc_source(), format!("{root}/search"));
    let check = |b: &str| {
        europepmc::parse_core_record(b, 1)
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    let err = f.get_checked(&key, None, &check).await.unwrap_err();
    assert!(matches!(err, FetchError::Malformed { .. }), "{err}");
    assert!(!Cache::new(&dir).path_for(&key).exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn an_html_page_with_an_article_element_is_not_jats_and_is_not_cached() {
    let page = "<!DOCTYPE html><html><body><article>Subscribe to read</article></body></html>";
    assert!(free_copy::is_jats_article(page).is_err());
    assert!(free_copy::is_jats_article(&fixture("europepmc_fulltext_PMC3197614.xml")).is_ok());

    let (root, _) = serve("200 OK", String::new(), page.into()).await;
    let dir = scratch("jats-html");
    let f = fetcher(&dir);
    let key = CacheKey::today(europepmc_source(), format!("{root}/PMC1/fullTextXML"));
    let err = f
        .get_checked(&key, Some("application/xml"), &|b: &str| {
            free_copy::is_jats_article(b)
        })
        .await
        .unwrap_err();
    assert!(matches!(err, FetchError::Malformed { .. }), "{err}");
    assert!(!Cache::new(&dir).path_for(&key).exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// A cache holding PMID 22028826's lookups, with `full_text` under the
/// Europe PMC full-text key and `pdf_text` under the PLOS PDF's text key.
fn seeded(name: &str, record: &str, full_text: &str, pdf_text: &str) -> (PathBuf, Fetcher) {
    let dir = scratch(name);
    let cache = Cache::new(&dir);
    let put = |k: CacheKey, body: &str| cache.put(&k, body).unwrap();
    put(
        CacheKey::today(europepmc_source(), europepmc::urls::core_record(22028826)),
        record,
    );
    put(
        CacheKey::today(
            europepmc_source(),
            europepmc::urls::full_text_xml("PMC3197614"),
        ),
        full_text,
    );
    put(
        CacheKey::today(free_copy::text_source(), PLOS_PDF),
        &free_copy::cached_text_body(PLOS_PDF, pdf_text),
    );
    put(
        unpaywall::cache_key(PLOS_DOI),
        &fixture("unpaywall_journal.pone.0026169.json"),
    );
    (dir.clone(), Fetcher::new(cache).unwrap())
}

fn reader(max_copies_tried: usize) -> FreeCopyReader {
    FreeCopyReader {
        unpaywall: configured(),
        pdf: PdfToText::default(),
        max_copies_tried,
    }
}

/// The captured record with `inEPMC` set to N, so the PDF copies are what is
/// listed.
fn record_without_epmc_text() -> String {
    let r = fixture("europepmc_core_22028826.json").replace(r#""inEPMC":"Y""#, r#""inEPMC":"N""#);
    assert!(r.contains(r#""inEPMC":"N""#), "the edit applied");
    r
}

#[tokio::test]
async fn a_cached_html_page_under_the_full_text_key_is_not_read_as_the_article() {
    let (dir, f) = seeded(
        "jats-html-cached",
        &fixture("europepmc_core_22028826.json"),
        "<!DOCTYPE html><html><body><article>Subscribe</article></body></html>",
        &fixture("pdftotext_22028826.txt"),
    );
    let s = free_copy::read(&f, &reader(3), pmid(22028826), None).await;
    assert!(
        matches!(&s.tried[0], (c, Err(CopyFailure::Download { .. })) if c.format == CopyFormat::JatsXml),
        "{:?}",
        s.tried
    );
    assert_eq!(s.verdict(), FreeCopyVerdict::Read);
    let copy = s.document.unwrap().origin.free_copy().unwrap().clone();
    assert_eq!(copy.format, CopyFormat::Pdf);
    assert_eq!(f.traffic().live_fetches, 0);
    let _ = std::fs::remove_dir_all(dir);
}

// --- The copy must be the paper -------------------------------------------------

#[tokio::test]
async fn a_copy_that_is_another_paper_is_not_read_and_says_nothing_about_this_one() {
    // Written for this rule: another paper whose reference list cites this
    // one, DOI and title both, which is where they must not count.
    let other = "Metformin and ADSS2\n\nAbstract\nMetformin raised ADSS2 2-fold in myotubes.\n\n\
                 References\n1. Moorwood C, et al. Drug Discovery for Duchenne Muscular Dystrophy \
                 via Utrophin Promoter Activation Screening. PLoS ONE. 2011. \
                 doi:10.1371/journal.pone.0026169\n";
    let (dir, f) = seeded("not-the-paper", &record_without_epmc_text(), "", other);
    // One copy: the next would be a live download.
    let s = free_copy::read(&f, &reader(1), pmid(22028826), None).await;
    assert!(s.document.is_none());
    assert!(
        matches!(&s.tried[0].1, Err(CopyFailure::NotThePaper { .. })),
        "{:?}",
        s.tried
    );
    assert_eq!(s.verdict(), FreeCopyVerdict::CopyNotThePaper);
    assert!(!s.verdict().is_about_the_paper());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_doi_matches_only_as_a_whole_doi_and_a_title_only_in_full() {
    let id = PaperIdentity {
        pmid: pmid(1),
        doi: Some("10.1000/abc.1".into()),
        title: Some("Nabumetone raises utrophin in muscle cells".into()),
    };
    assert!(
        id.check_text("PLoS ONE doi:10.1000/abc.1\nAbstract")
            .is_ok()
    );
    assert!(id.check_text("https://doi.org/10.1000/ABC.1.").is_ok());
    assert!(id.check_text("doi:10.1000/abc.12").is_err(), "another DOI");
    assert!(
        id.check_text("doi:10.1000/abc.1.g001").is_err(),
        "a figure DOI"
    );
    assert!(
        id.check_text("Nabumetone Raises Utro-\nphin in Muscle Cells\n")
            .is_ok()
    );
    assert!(id.check_text("Nabumetone raises utrophin\n").is_err());
    let nothing = PaperIdentity {
        pmid: pmid(1),
        doi: None,
        title: None,
    };
    assert!(
        nothing.check_text("anything").is_err(),
        "nothing to check against"
    );
}

#[test]
fn a_jats_article_is_identified_by_its_pmid_doi_or_title() {
    let xml = fixture("europepmc_fulltext_PMC3197614.xml");
    let by_pmid = PaperIdentity {
        pmid: pmid(22028826),
        doi: None,
        title: None,
    };
    assert!(by_pmid.check_jats(&xml).is_ok());
    let wrong = PaperIdentity {
        pmid: pmid(36058289),
        doi: Some("10.1016/j.ejphar.2022.175234".into()),
        title: Some("Metformin enhances ADSS2 expression in skeletal muscle".into()),
    };
    assert!(wrong.check_jats(&xml).is_err());
}

// --- Gene symbols in their own case --------------------------------------------

fn copy(url: &str) -> FreeCopyCitation {
    FreeCopyCitation {
        url: url.to_string(),
        host: free_copy::host_of(url),
        host_type: None,
        version: CopyVersion::Published,
        license: None,
        found_by: CopyIndex::Unpaywall,
        format: CopyFormat::Pdf,
        retrieved: None,
        fetched_from: None,
    }
}

#[test]
fn a_gene_symbol_that_is_also_a_word_is_matched_in_its_own_case_only() {
    let vocab = GeneVocabulary::new(
        None,
        [
            "REST".to_string(),
            "RE1 silencing transcription factor".to_string(),
        ],
    );
    let chem = ChemicalNames::new("MESH:D1", ["valproate".to_string()]);
    let text = "Abstract\nCells at rest showed a 2-fold rise; with Valproate, REST rose 3-fold and \
                re1 silencing transcription factor fell.\n";
    let mut doc = free_copy::to_document(pmid(1), None, text, copy("https://example.org/a.pdf"));
    free_copy::ground(&mut doc, &vocab, &chem);
    let of = |kind: AnnotationKind| -> Vec<String> {
        doc.passages
            .iter()
            .flat_map(|p| &p.annotations)
            .filter(|a| a.kind == kind)
            .map(|a| a.text.clone())
            .collect()
    };
    assert_eq!(
        of(AnnotationKind::Gene),
        ["REST", "re1 silencing transcription factor"]
    );
    assert_eq!(
        of(AnnotationKind::Chemical),
        ["Valproate"],
        "a compound name matches in any case"
    );
}

// --- Downloads go only to public https hosts ------------------------------------

#[test]
fn a_download_target_must_be_public_https() {
    let refused = |u: &str| refusal_to_download(&reqwest::Url::parse(u).unwrap());
    assert_eq!(refused("https://journals.plos.org/plosone/x.pdf"), None);
    for bad in [
        "http://journals.plos.org/x.pdf",
        "https://127.0.0.1/x.pdf",
        "https://localhost/x.pdf",
        "https://10.0.0.5/x.pdf",
        "https://192.168.1.1/x.pdf",
        "https://172.16.0.1/x.pdf",
        "https://169.254.169.254/latest/meta-data/",
        "https://100.64.0.1/x.pdf",
        "https://[::1]/x.pdf",
        "https://[fe80::1]/x.pdf",
        "https://[fd00::1]/x.pdf",
        "https://[::ffff:127.0.0.1]/x.pdf",
        "https://0.0.0.0/x.pdf",
        "https://2130706433/x.pdf",
        "ftp://journals.plos.org/x.pdf",
    ] {
        assert!(refused(bad).is_some(), "{bad} was allowed");
    }
    assert!(refusal_of_host("journals.plos.org").is_none());
}

#[tokio::test]
async fn a_download_redirected_to_a_plain_http_or_loopback_host_is_refused() {
    let (target, target_hits) = serve(
        "200 OK",
        "content-type: application/pdf\r\n".into(),
        "%PDF-1.4".into(),
    )
    .await;
    let (start, _) = serve(
        "302 Found",
        format!("location: {target}/x.pdf\r\n"),
        String::new(),
    )
    .await;
    let dir = scratch("dl-redirect");
    let err = fetcher(&dir)
        .get_bytes(
            &free_copy::text_source(),
            &format!("{start}/x.pdf"),
            "application/pdf",
            1 << 20,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, FetchError::RedirectRefused { .. }), "{err}");
    assert_eq!(
        target_hits.load(Ordering::SeqCst),
        0,
        "the redirect was followed"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_download_records_the_url_its_bytes_came_from() {
    let (root, _) = serve("200 OK", String::new(), "%PDF-1.4".into()).await;
    let dir = scratch("dl-final");
    let url = format!("{root}/x.pdf");
    let (bytes, from) = fetcher(&dir)
        .get_bytes(&free_copy::text_source(), &url, "application/pdf", 1 << 20)
        .await
        .unwrap();
    assert_eq!(bytes, b"%PDF-1.4");
    assert_eq!(from, url);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_listed_copy_on_a_loopback_host_is_never_requested() {
    let (root, hits) = serve("200 OK", String::new(), "%PDF-1.4".into()).await;
    let doi = "10.1016/j.ejphar.2022.175234";
    // Unpaywall's captured record for this DOI with one location added,
    // pointing at this machine: written for this rule.
    let mut record: serde_json::Value =
        serde_json::from_str(&fixture("unpaywall_j.ejphar.2022.175234.json")).unwrap();
    record["is_oa"] = true.into();
    record["oa_locations"] = serde_json::json!([{
        "url": format!("{root}/x.pdf"),
        "url_for_pdf": format!("{root}/x.pdf"),
        "host_type": "repository",
        "version": "acceptedVersion",
        "license": null,
        "is_best": true,
    }]);
    let dir = scratch("loopback-listing");
    let cache = Cache::new(&dir);
    cache
        .put(
            &CacheKey::today(europepmc_source(), europepmc::urls::core_record(36058289)),
            &fixture("europepmc_core_36058289.json"),
        )
        .unwrap();
    cache
        .put(&unpaywall::cache_key(doi), &record.to_string())
        .unwrap();
    let f = Fetcher::new(cache).unwrap();
    let s = free_copy::read(&f, &reader(3), pmid(36058289), None).await;
    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "the listed loopback URL was requested"
    );
    assert!(
        matches!(&s.tried[0].1, Err(CopyFailure::Download { reason }) if reason.contains("loopback")),
        "{:?}",
        s.tried
    );
    assert_eq!(s.verdict(), FreeCopyVerdict::CopyUnreadable);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_read_copy_names_the_url_its_text_came_from() {
    let (dir, f) = seeded(
        "fetched-from",
        &record_without_epmc_text(),
        "",
        &fixture("pdftotext_22028826.txt"),
    );
    let s = free_copy::read(&f, &reader(1), pmid(22028826), None).await;
    let copy = s.document.unwrap().origin.free_copy().unwrap().clone();
    assert_eq!(copy.fetched_from.as_deref(), Some(PLOS_PDF));
    let _ = std::fs::remove_dir_all(dir);
}
