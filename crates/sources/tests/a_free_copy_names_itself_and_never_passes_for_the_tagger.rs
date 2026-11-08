//! `D-058` step 3: reading a free copy of a paper PubTator has no full text
//! for, without letting that copy pass for PubTator's text.
//!
//! Every fixture is a captured response, not a struct literal (`D-038`):
//!
//! - `europepmc_core_22028826.json`, `europepmc_core_36058289.json`: Europe
//!   PMC `core` records, 2026-11-07. The first is open access with free PDF
//!   links; the second is the metformin -> ADSS2 paper, subscription only.
//! - `unpaywall_journal.pone.0026169.json`, `unpaywall_j.ejphar.2022.175234.json`:
//!   Unpaywall's records for the same two DOIs. The second is `closed`.
//! - `unpaywall_404.html`: the body Unpaywall sent for a DOI it does not know.
//! - `pdftotext_22028826.txt`: `pdftotext -enc UTF-8 -nopgbrk` of the PLOS ONE
//!   PDF Unpaywall lists for PMID 22028826 (Moorwood et al. 2011, CC BY 4.0).
//! - `pdf_truncated_22028826.pdf`: the first 4,096 bytes of that PDF.
//! - `hgnc_fetch_utrn.json`, `pubtator_autocomplete_nabumetone.json`: the
//!   gene and compound records the vocabulary is built from.

use dr_core::Pmid;
use dr_sources::bioc::{
    AnnotationKind, GeneMatch, GeneVocabulary, Grounding, MentionSource, Section, TextOrigin,
};
use dr_sources::europepmc::{self, Availability};
use dr_sources::free_copy::{
    self, ChemicalNames, CopyFailure, CopyFormat, CopyIndex, CopyVersion, EuropePmcLookup,
    FreeCopyCitation, FreeCopySearch, FreeCopyVerdict,
};
use dr_sources::pdftotext::{PdfError, PdfToText};
use dr_sources::unpaywall::{self, UnpaywallAccess, UnpaywallEmail, UnpaywallLookup};
use dr_sources::{Cache, CacheKey, Fetcher, hgnc, pubtator};
use std::path::PathBuf;
use tempfile::TempDir;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap_or_else(|e| panic!("fixture {name}: {e}"))
}

fn fixture_bytes(name: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name),
    )
    .unwrap()
}

/// A path that does not exist yet, inside a directory removed with
/// everything under it when the returned guard drops.
fn scratch(name: &str) -> (TempDir, PathBuf) {
    let tmp = tempfile::Builder::new()
        .prefix(&format!("dr-free-copy-{name}-"))
        .tempdir()
        .unwrap();
    let dir = tmp.path().join(name);
    (tmp, dir)
}

fn pmid(n: u32) -> Pmid {
    Pmid::new(n).unwrap()
}

fn utrn() -> GeneVocabulary {
    let doc = hgnc::parse_fetch(&fixture("hgnc_fetch_utrn.json"))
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
    let hits = pubtator::parse_entities(&fixture("pubtator_autocomplete_nabumetone.json")).unwrap();
    ChemicalNames::from_entity("nabumetone", &hits[0]).unwrap()
}

fn plos_copy() -> FreeCopyCitation {
    let rec = unpaywall::parse_record(&fixture("unpaywall_journal.pone.0026169.json")).unwrap();
    let best = rec.pdf_locations().next().unwrap().clone();
    FreeCopyCitation {
        url: best.url_for_pdf.clone().unwrap(),
        host: free_copy::host_of(best.url_for_pdf.as_deref().unwrap()),
        host_type: best.host_type,
        version: best.version,
        license: best.license,
        found_by: CopyIndex::Unpaywall,
        format: free_copy::CopyFormat::Pdf,
        retrieved: None,
        fetched_from: None,
    }
}

fn plos_document() -> dr_sources::bioc::BiocDocument {
    free_copy::to_document(
        pmid(22028826),
        None,
        &fixture("pdftotext_22028826.txt"),
        plos_copy(),
    )
}

// --- Europe PMC ------------------------------------------------------------

#[test]
fn europe_pmc_lists_the_open_copies_and_says_which_it_serves_itself() {
    let r = europepmc::parse_core_record(&fixture("europepmc_core_22028826.json"), 22028826)
        .unwrap()
        .expect("record present");
    assert_eq!(r.doi.as_deref(), Some("10.1371/journal.pone.0026169"));
    assert_eq!(r.pmcid.as_deref(), Some("PMC3197614"));
    assert!(r.is_open_access && r.in_pmc && !r.author_manuscript);
    let pdfs: Vec<_> = r.free_pdf_links().collect();
    assert_eq!(
        pdfs.len(),
        2,
        "two open PDFs; the HTML and the DOI link are not PDFs"
    );
    let own = pdfs.iter().find(|l| l.site == "Europe_PMC").unwrap();
    assert_eq!(r.version_of(own), CopyVersion::Published);
    assert_eq!(r.license_of(own).as_deref(), Some("cc by"));
    // A link Europe PMC relays from another index states no version of its own.
    let relayed = pdfs.iter().find(|l| l.site == "Unpaywall").unwrap();
    assert_eq!(r.version_of(relayed), CopyVersion::NotStated);
    assert_eq!(r.license_of(relayed), None);
}

#[test]
fn the_metformin_adss2_paper_has_no_free_copy_on_europe_pmc() {
    let r = europepmc::parse_core_record(&fixture("europepmc_core_36058289.json"), 36058289)
        .unwrap()
        .expect("record present");
    assert_eq!(r.doi.as_deref(), Some("10.1016/j.ejphar.2022.175234"));
    assert_eq!(r.pmcid, None);
    assert!(!r.is_open_access);
    assert_eq!(r.free_pdf_links().count(), 0);
    assert!(
        r.links
            .iter()
            .all(|l| l.availability == Availability::Subscription)
    );
}

#[test]
fn a_record_for_another_pmid_is_not_read_as_this_one() {
    let body = fixture("europepmc_core_22028826.json");
    assert_eq!(europepmc::parse_core_record(&body, 36058289).unwrap(), None);
}

// --- Unpaywall -------------------------------------------------------------

#[test]
fn unpaywall_states_version_licence_and_host_for_each_copy() {
    let rec = unpaywall::parse_record(&fixture("unpaywall_journal.pone.0026169.json")).unwrap();
    assert!(rec.is_oa);
    let pdfs: Vec<_> = rec.pdf_locations().collect();
    assert_eq!(pdfs.len(), 1, "only the publisher location has url_for_pdf");
    assert_eq!(pdfs[0].version, CopyVersion::Published);
    assert_eq!(pdfs[0].license.as_deref(), Some("cc-by"));
    assert_eq!(pdfs[0].host_type.as_deref(), Some("publisher"));
    // A repository copy Unpaywall calls `submittedVersion` is a preprint.
    assert!(
        rec.locations
            .iter()
            .any(|l| l.version == CopyVersion::Preprint)
    );
}

#[test]
fn a_closed_doi_is_no_pdf_copy() {
    let resp = dr_sources::CachedResponse {
        body: fixture("unpaywall_j.ejphar.2022.175234.json"),
        provenance: Cache::provenance_for(&unpaywall::cache_key("10.1016/j.ejphar.2022.175234")),
        from_cache: true,
    };
    let got = unpaywall::classify("10.1016/j.ejphar.2022.175234".into(), Ok(resp));
    assert_eq!(
        got,
        UnpaywallLookup::NoPdfCopy {
            doi: "10.1016/j.ejphar.2022.175234".into(),
            oa_status: Some("closed".into()),
        }
    );
}

#[tokio::test]
async fn without_an_address_unpaywall_is_not_asked_and_says_so() {
    let (_tmp, dir) = scratch("noconf");
    let fetcher = Fetcher::new(Cache::new(dir)).unwrap();
    let got = unpaywall::lookup(
        &fetcher,
        &UnpaywallAccess::NotConfigured,
        Some("10.1371/journal.pone.0026169"),
    )
    .await;
    assert_eq!(got, UnpaywallLookup::NotConfigured);
    assert_eq!(fetcher.traffic().total(), 0, "nothing was sent");
}

#[tokio::test]
async fn without_a_doi_unpaywall_is_not_asked_and_says_so() {
    let (_tmp, dir) = scratch("nodoi");
    let fetcher = Fetcher::new(Cache::new(dir)).unwrap();
    let access = UnpaywallAccess::Configured(UnpaywallEmail::parse("a@b.example").unwrap());
    assert_eq!(
        unpaywall::lookup(&fetcher, &access, None).await,
        UnpaywallLookup::NoDoi
    );
    assert_eq!(
        unpaywall::lookup(&fetcher, &access, Some("PMC3197614")).await,
        UnpaywallLookup::NoDoi
    );
    assert_eq!(fetcher.traffic().total(), 0);
}

#[tokio::test]
async fn a_cached_unpaywall_record_is_found_by_its_doi() {
    let (_tmp, dir) = scratch("located");
    let cache = Cache::new(&dir);
    let doi = "10.1371/journal.pone.0026169";
    cache
        .put(
            &unpaywall::cache_key(doi),
            &fixture("unpaywall_journal.pone.0026169.json"),
        )
        .unwrap();
    let fetcher = Fetcher::new(cache).unwrap();
    let access = UnpaywallAccess::Configured(UnpaywallEmail::parse("a@b.example").unwrap());
    let got = unpaywall::lookup(
        &fetcher,
        &access,
        Some("https://doi.org/10.1371/JOURNAL.PONE.0026169"),
    )
    .await;
    assert!(matches!(got, UnpaywallLookup::Located { .. }), "{got:?}");
    assert_eq!(fetcher.traffic().cache_hits, 1);
}

/// One canned HTTP response, served once.
async fn serve_once(status: &'static str, body: String) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        if let Ok((mut s, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf).await;
            let resp = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
        }
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn a_404_is_no_record_and_the_address_reaches_no_log_or_error() {
    let secret = "someone@example.org";
    let root = serve_once("404 Not Found", fixture("unpaywall_404.html")).await;
    let (_tmp, dir) = scratch("404");
    let fetcher =
        Fetcher::with_retry_policy(Cache::new(dir), dr_sources::http::RetryPolicy::none()).unwrap();
    let doi = "10.9999/does-not-exist";
    let key = unpaywall::cache_key(doi);
    let url = format!("{root}/v2/{doi}?email={}", urlencoding::encode(secret));
    let resp = fetcher
        .get_keyed_privately(&key, &url, secret, &|_| Ok(()))
        .await;

    let shown = format!("{resp:?}");
    assert!(
        !shown.contains("someone"),
        "error carries the address: {shown}"
    );
    for f in fetcher.failures().entries() {
        assert!(!f.url.contains("someone"), "failure log carries it: {f}");
    }
    assert_eq!(
        unpaywall::classify(doi.into(), resp),
        UnpaywallLookup::NoRecord { doi: doi.into() }
    );
    assert_eq!(fetcher.traffic().absent, 1, "a 404 is an answer (D-029)");
}

#[tokio::test]
async fn an_address_echoed_in_a_response_is_not_written_to_the_cache() {
    let secret = "someone@example.org";
    let echoed = fixture("unpaywall_journal.pone.0026169.json").replacen(
        '{',
        &format!("{{\"echo\": \"{secret}\", "),
        1,
    );
    let root = serve_once("200 OK", echoed).await;
    let (_tmp, dir) = scratch("echo");
    let fetcher = Fetcher::new(Cache::new(&dir)).unwrap();
    let key = unpaywall::cache_key("10.1371/journal.pone.0026169");
    let url = format!("{root}/v2/x?email={secret}");
    let check = |b: &str| {
        unpaywall::parse_record_for(b, "10.1371/journal.pone.0026169")
            .map(|_| ())
            .map_err(|e| e.to_string())
    };
    let resp = fetcher
        .get_keyed_privately(&key, &url, secret, &check)
        .await
        .unwrap();
    assert!(!resp.body.contains(secret));
    let on_disk = std::fs::read_to_string(Cache::new(&dir).path_for(&key)).unwrap();
    assert!(!on_disk.contains(secret));
    assert!(unpaywall::parse_record(&on_disk).is_ok());
}

// --- Which copy, and which state --------------------------------------------

fn epmc(name: &str, pmid: u32) -> EuropePmcLookup {
    EuropePmcLookup::Record(Box::new(
        europepmc::parse_core_record(&fixture(name), pmid)
            .unwrap()
            .unwrap(),
    ))
}

#[test]
fn the_two_indexes_are_merged_and_the_better_described_entry_wins() {
    let up = UnpaywallLookup::Located {
        record: unpaywall::parse_record(&fixture("unpaywall_journal.pone.0026169.json")).unwrap(),
    };
    let c = free_copy::candidates(&epmc("europepmc_core_22028826.json", 22028826), &up);
    assert_eq!(c.len(), 3, "the PLOS PDF is listed by both and kept once");
    // Europe PMC's own marked-up text comes first.
    assert_eq!(c[0].format, CopyFormat::JatsXml);
    assert!(
        c[0].url.ends_with("/PMC3197614/fullTextXML"),
        "{}",
        c[0].url
    );
    assert_eq!(c[0].license.as_deref(), Some("cc by"));
    assert_eq!(c[1].host, "journals.plos.org");
    assert_eq!(c[1].found_by, CopyIndex::Unpaywall);
    assert_eq!(c[1].version, CopyVersion::Published);
    assert_eq!(c[2].host, "europepmc.org");
}

fn search(europepmc: EuropePmcLookup, unpaywall: UnpaywallLookup) -> FreeCopySearch {
    FreeCopySearch {
        pmid: pmid(36058289),
        doi: Some("10.1016/j.ejphar.2022.175234".into()),
        europepmc,
        unpaywall,
        tried: Vec::new(),
        document: None,
    }
}

#[test]
fn every_way_of_having_no_text_is_its_own_state() {
    let closed = || epmc("europepmc_core_36058289.json", 36058289);
    let doi = "10.1016/j.ejphar.2022.175234".to_string();

    let s = search(closed(), UnpaywallLookup::NotConfigured);
    assert_eq!(s.verdict(), FreeCopyVerdict::UnpaywallNotConfigured);
    assert!(!s.verdict().is_about_the_paper());

    let s = search(closed(), UnpaywallLookup::NoDoi);
    assert_eq!(s.verdict(), FreeCopyVerdict::NoDoi);
    assert!(!s.verdict().is_about_the_paper());

    let s = search(
        closed(),
        UnpaywallLookup::NoPdfCopy {
            doi: doi.clone(),
            oa_status: Some("closed".into()),
        },
    );
    assert_eq!(s.verdict(), FreeCopyVerdict::NoOpenCopy);
    assert!(s.verdict().is_about_the_paper(), "both indexes answered");

    let s = search(
        EuropePmcLookup::Unavailable {
            reason: "503".into(),
        },
        UnpaywallLookup::NoPdfCopy {
            doi: doi.clone(),
            oa_status: None,
        },
    );
    assert_eq!(s.verdict(), FreeCopyVerdict::IndexUnavailable);
    assert!(!s.verdict().is_about_the_paper());

    // A 404 is about Unpaywall's coverage of the DOI, not about the paper.
    let mut s = search(closed(), UnpaywallLookup::NoRecord { doi });
    assert_eq!(s.verdict(), FreeCopyVerdict::UnpaywallNoRecord);
    assert!(!s.verdict().is_about_the_paper());
    s.tried
        .push((plos_copy(), Err(CopyFailure::Pdf(PdfError::NotAPdf))));
    assert_eq!(s.verdict(), FreeCopyVerdict::CopyUnreadable);
    assert!(!s.verdict().is_about_the_paper());

    s.document = Some(plos_document());
    assert_eq!(s.verdict(), FreeCopyVerdict::Read);
}

// --- PDF to text --------------------------------------------------------------

/// The real converter. A machine without it fails these tests rather than
/// passing them unexercised; set `DR_SKIP_PDFTOTEXT=1` to skip them, which
/// then says so.
fn converter() -> Option<PdfToText> {
    let p = PdfToText::default();
    if p.is_available() {
        return Some(p);
    }
    assert!(
        std::env::var_os("DR_SKIP_PDFTOTEXT").is_some(),
        "pdftotext is not at {}: install poppler-utils, or set DR_SKIP_PDFTOTEXT=1 to skip \
         the tests that run it",
        p.binary.display()
    );
    eprintln!(
        "SKIPPED: pdftotext is not at {} and DR_SKIP_PDFTOTEXT is set",
        p.binary.display()
    );
    None
}

#[tokio::test]
async fn a_truncated_pdf_is_a_conversion_failure_not_empty_text() {
    let Some(p) = converter() else { return };
    let got = p
        .convert(&fixture_bytes("pdf_truncated_22028826.pdf"))
        .await;
    assert!(matches!(got, Err(PdfError::ToolFailed { .. })), "{got:?}");
}

#[tokio::test]
async fn an_html_page_under_a_pdf_link_is_refused_before_conversion() {
    let p = PdfToText::default();
    let got = p.convert(fixture("unpaywall_404.html").as_bytes()).await;
    assert_eq!(got, Err(PdfError::NotAPdf));
}

#[tokio::test]
async fn a_pdf_with_a_text_layer_converts() {
    let Some(p) = converter() else { return };
    // The smallest well-formed PDF that draws one word.
    let pdf = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 4 0 R>>>>/Contents 5 0 R>>endobj\n4 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj\n5 0 obj<</Length 44>>stream\nBT /F1 12 Tf 72 720 Td (Results) Tj ET\nendstream\nendobj\ntrailer<</Root 1 0 R>>\n%%EOF\n";
    assert_eq!(p.convert(pdf).await.unwrap().trim(), "Results");
}

#[tokio::test]
async fn the_page_limit_reaches_the_real_converter() {
    let Some(p) = converter() else { return };
    // Two pages, each drawing one word; a one-page limit reads the first.
    let pdf = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R 6 0 R]/Count 2>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 4 0 R>>>>/Contents 5 0 R>>endobj\n4 0 obj<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>endobj\n5 0 obj<</Length 41>>stream\nBT /F1 12 Tf 72 720 Td (First) Tj ET\nendstream\nendobj\n6 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 4 0 R>>>>/Contents 7 0 R>>endobj\n7 0 obj<</Length 42>>stream\nBT /F1 12 Tf 72 720 Td (Second) Tj ET\nendstream\nendobj\ntrailer<</Root 1 0 R>>\n%%EOF\n";
    let both = p.convert(pdf).await.unwrap();
    assert!(both.contains("First") && both.contains("Second"), "{both}");
    let first = PdfToText { max_pages: 1, ..p }.convert(pdf).await.unwrap();
    assert!(
        first.contains("First") && !first.contains("Second"),
        "{first}"
    );
}

// --- Sections -------------------------------------------------------------------

fn section_of(doc: &dr_sources::bioc::BiocDocument, needle: &str) -> Section {
    doc.locate_verbatim(needle)
        .unwrap_or_else(|| panic!("{needle:?} is not in the free copy"))
        .section
}

#[test]
fn the_free_copy_finds_the_papers_sections() {
    let doc = plos_document();
    for s in [
        Section::Abstract,
        Section::Introduction,
        Section::Methods,
        Section::Results,
        Section::Discussion,
        Section::Reference,
        Section::FreeCopyLegend,
    ] {
        assert!(
            doc.passages.iter().any(|p| p.section == s),
            "no passage placed in {s:?}"
        );
    }
    assert!(doc.has_body_text());
}

#[test]
fn a_results_paragraph_reports_and_a_legend_does_not() {
    let doc = plos_document();
    // Results text: admitted.
    let r = section_of(
        &doc,
        "nabumetone treatment resulted in a 1.2-fold increase in utrophin protein",
    );
    assert_eq!(r, Section::Results);
    assert!(r.reports_a_measured_result());
    // The Figure 5 legend states the 1.8-fold mRNA result. Placed, not admitted.
    let l = section_of(
        &doc,
        "Nabumetone produced a statistically significant, 1.8-fold increase in utrophin A mRNA.",
    );
    assert_eq!(l, Section::FreeCopyLegend);
    assert!(!l.reports_a_measured_result());
}

#[test]
fn text_no_heading_placed_reports_nothing() {
    let doc = plos_document();
    // The introduction's first column comes straight after the abstract,
    // before the `Introduction` heading. It cites another paper's number.
    let s = section_of(
        &doc,
        "Dystrophin and utrophin share 74% similarity at the amino acid level",
    );
    assert!(!s.reports_a_measured_result(), "{s:?}");
    // The discussion's borrowed threshold.
    let d = section_of(&doc, "In conclusion, we have taken a novel approach");
    assert_eq!(d, Section::Discussion);
    // The abstract closes at its first paragraph break: the citation block
    // after it is not abstract.
    let c = section_of(&doc, "Received February 28, 2011");
    assert!(!c.reports_a_measured_result(), "{c:?}");
    assert_eq!(
        section_of(
            &doc,
            "nabumetone, is able to upregulate endogenous utrophin mRNA"
        ),
        Section::Abstract
    );
}

#[test]
fn running_heads_and_page_numbers_are_removed() {
    let doc = plos_document();
    assert!(
        doc.passages
            .iter()
            .all(|p| !p.text.contains("PLoS ONE | www.plosone.org")),
        "the running foot repeats on every page"
    );
}

// --- Grounding ---------------------------------------------------------------------

#[test]
fn a_free_copy_mention_is_a_name_match_and_never_the_tagger() {
    let mut doc = plos_document();
    let vocab = utrn();
    let chem = nabumetone();
    assert_eq!(chem.mesh(), "MESH:D000077430");
    free_copy::ground(&mut doc, &vocab, &chem);

    assert!(
        doc.passages
            .iter()
            .flat_map(|p| &p.annotations)
            .all(|a| a.source == MentionSource::NameMatch),
        "nothing in a free copy came from the tagger"
    );
    assert!(
        doc.passages
            .iter()
            .flat_map(|p| &p.annotations)
            .filter(|a| a.kind == AnnotationKind::Gene)
            .all(|a| a.identifier.is_none()),
        "a name match resolves no gene accession"
    );

    let about: Vec<_> = doc
        .candidate_statements(false)
        .into_iter()
        .filter_map(|c| c.is_about(chem.mesh(), &vocab).map(|m| (c, m)))
        .collect();
    assert!(
        about.iter().any(|(c, _)| c
            .sentence
            .text
            .contains("resulted in a 1.2-fold increase in utrophin protein")),
        "the Results sentence carrying the protein result is selected"
    );
    for (c, m) in &about {
        assert_eq!(*m, GeneMatch::HgncName, "never matched on an accession");
        assert!(c.section.reports_a_measured_result());
        for g in c.genes.iter().chain(&c.chemicals) {
            assert_eq!(g.grounding, Grounding::NameMatchOnly);
            assert!(!g.grounding.is_annotated_here());
        }
    }
    // The legend's 1.8-fold sentence is not selected: legends are not admitted.
    assert!(about.iter().all(|(c, _)| {
        !c.sentence
            .text
            .contains("1.8-fold increase in utrophin A mRNA")
    }));
}

#[test]
fn a_name_is_matched_as_a_whole_word_only() {
    let vocab = GeneVocabulary::new(None, ["ADSS".to_string()]);
    let chem = ChemicalNames::new("MESH:D008687", ["metformin".to_string()]);
    let text =
        "Abstract\nMetformin raised ADSS2 by 2-fold and ADSS by 3-fold; metformins did not.\n";
    let mut doc = free_copy::to_document(pmid(1), None, text, plos_copy());
    free_copy::ground(&mut doc, &vocab, &chem);
    let found: Vec<&str> = doc
        .passages
        .iter()
        .flat_map(|p| &p.annotations)
        .map(|a| a.text.as_str())
        .collect();
    assert_eq!(found, ["Metformin", "ADSS"], "not ADSS2, not metformins");
}

#[test]
fn grounding_leaves_a_pubtator_document_to_its_tagger() {
    let mut doc = dr_sources::bioc::parse_biocjson(&fixture("pubtator_biocjson_22028826.json"))
        .unwrap()
        .remove(0);
    assert_eq!(doc.origin, TextOrigin::PubTator);
    let before = doc.clone();
    free_copy::ground(&mut doc, &utrn(), &nabumetone());
    assert_eq!(doc, before);
}

#[test]
fn the_document_names_its_copy() {
    let doc = plos_document();
    let copy = doc.origin.free_copy().expect("a free copy names itself");
    assert_eq!(copy.version, CopyVersion::Published);
    assert_eq!(copy.license.as_deref(), Some("cc-by"));
    let shown = copy.to_string();
    assert!(shown.contains("journals.plos.org"), "{shown}");
    assert!(shown.contains("published version"), "{shown}");
}

/// A cache holding what one paper's lookups returned. `europepmc_record` is
/// the captured record, edited where a test says so.
fn seeded_cache(name: &str, europepmc_record: &str) -> (TempDir, Fetcher) {
    let (tmp, dir) = scratch(name);
    let cache = Cache::new(&dir);
    let put = |k: CacheKey, body: &str| {
        cache.put(&k, body).unwrap();
    };
    put(
        CacheKey::today(free_copy::text_source(), &plos_copy().url),
        &free_copy::cached_text_body(&plos_copy().url, &fixture("pdftotext_22028826.txt")),
    );
    put(
        CacheKey::today(
            dr_core::provenance::DbSource::Other("europepmc".into()),
            europepmc::urls::core_record(22028826),
        ),
        europepmc_record,
    );
    put(
        CacheKey::today(
            dr_core::provenance::DbSource::Other("europepmc".into()),
            europepmc::urls::full_text_xml("PMC3197614"),
        ),
        &fixture("europepmc_fulltext_PMC3197614.xml"),
    );
    put(
        unpaywall::cache_key("10.1371/journal.pone.0026169"),
        &fixture("unpaywall_journal.pone.0026169.json"),
    );
    (tmp, Fetcher::new(cache).unwrap())
}

fn configured() -> free_copy::FreeCopyReader {
    free_copy::FreeCopyReader {
        unpaywall: UnpaywallAccess::Configured(UnpaywallEmail::parse("a@b.example").unwrap()),
        pdf: PdfToText::default(),
        max_copies_tried: 3,
    }
}

#[tokio::test]
async fn europe_pmcs_own_text_is_read_first_and_says_it_is_xml() {
    let (_tmp, fetcher) = seeded_cache("jats", &fixture("europepmc_core_22028826.json"));
    let s = free_copy::read(&fetcher, &configured(), pmid(22028826), None).await;
    assert_eq!(s.verdict(), FreeCopyVerdict::Read);
    assert_eq!(fetcher.traffic().live_fetches, 0, "{}", fetcher.traffic());
    let doc = s.document.unwrap();
    let copy = doc.origin.free_copy().unwrap();
    assert_eq!(copy.format, CopyFormat::JatsXml);
    assert!(copy.to_string().contains("JATS XML"));
    assert_eq!(doc.pmcid.as_deref(), Some("PMC3197614"));

    // The publisher's markup places the same sentences the PDF splitter does.
    assert_eq!(
        section_of(
            &doc,
            "nabumetone treatment resulted in a 1.2-fold increase in utrophin protein"
        ),
        Section::Results
    );
    assert_eq!(
        section_of(
            &doc,
            "Nabumetone produced a statistically significant, 1.8-fold increase in utrophin A mRNA."
        ),
        Section::FreeCopyLegend
    );
    assert_eq!(
        section_of(
            &doc,
            "nabumetone, is able to upregulate endogenous utrophin mRNA"
        ),
        Section::Abstract
    );
    assert_eq!(
        section_of(&doc, "In conclusion, we have taken a novel approach"),
        Section::Discussion
    );
}

#[tokio::test]
async fn a_pdf_copy_is_read_from_cached_text_without_a_download() {
    // The captured record with `inEPMC` set to N, standing in for a paper
    // Europe PMC lists but does not hold: the PDF copies are what is left.
    let record =
        fixture("europepmc_core_22028826.json").replace(r#""inEPMC":"Y""#, r#""inEPMC":"N""#);
    assert!(record.contains(r#""inEPMC":"N""#), "the edit applied");
    let (_tmp, fetcher) = seeded_cache("pdf", &record);
    let s = free_copy::read(&fetcher, &configured(), pmid(22028826), None).await;
    assert_eq!(s.verdict(), FreeCopyVerdict::Read);
    assert_eq!(fetcher.traffic().live_fetches, 0, "{}", fetcher.traffic());
    let doc = s.document.unwrap();
    let copy = doc.origin.free_copy().unwrap();
    assert_eq!(copy.format, CopyFormat::Pdf);
    assert_eq!(copy.host, "journals.plos.org");
    assert!(copy.retrieved.is_some());
}

/// Europe PMC's full-text endpoint answers a JSON-only `Accept` with 406,
/// which is what the default client sends. Measured 2026-11-07 on
/// `PMC11353366/fullTextXML`.
#[tokio::test]
async fn the_full_text_request_asks_for_xml() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        if let Ok((mut s, _)) = listener.accept().await {
            let mut buf = vec![0u8; 8192];
            let n = s.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
            let (status, body) = if req.contains("accept: application/xml") {
                ("200 OK", "<article>ok</article>")
            } else {
                ("406 Not Acceptable", "")
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
        }
    });
    let (_tmp, dir) = scratch("accept");
    let fetcher =
        Fetcher::with_retry_policy(Cache::new(dir), dr_sources::http::RetryPolicy::none()).unwrap();
    let key = CacheKey::today(
        dr_core::provenance::DbSource::Other("europepmc".into()),
        format!("http://{addr}/PMC1/fullTextXML"),
    );
    let got = fetcher
        .get_accepting(&key, "application/xml")
        .await
        .unwrap();
    assert_eq!(got.body, "<article>ok</article>");
}

/// Gold open access with only a landing page: a copy exists and this route
/// cannot read it, which is not "no open copy".
#[test]
fn an_open_copy_with_no_pdf_link_is_not_reported_as_no_copy() {
    let doi = "10.1016/j.jphs.2024.11.006";
    let resp = dr_sources::CachedResponse {
        body: fixture("unpaywall_j.jphs.2024.11.006.json"),
        provenance: Cache::provenance_for(&unpaywall::cache_key(doi)),
        from_cache: true,
    };
    let got = unpaywall::classify(doi.into(), Ok(resp));
    assert_eq!(
        got,
        UnpaywallLookup::OpenWithoutPdf {
            doi: doi.into(),
            oa_status: Some("gold".into()),
        }
    );
    let s = search(epmc("europepmc_core_36058289.json", 36058289), got);
    assert_eq!(s.verdict(), FreeCopyVerdict::OpenCopyNotReadable);
    assert!(!s.verdict().is_about_the_paper());
}
