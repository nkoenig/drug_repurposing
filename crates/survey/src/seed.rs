//! Putting a paper or a search into a cache as the sources would have, for
//! tests and tools that must not reach the network.
//!
//! A survey read from a seeded cache takes the same path as one replayed
//! from a real cache, which is the path a re-run takes anyway (invariant 4).

use dr_core::provenance::DbSource;
use dr_sources::cache::{Cache, CacheError, CacheKey};
use dr_sources::europepmc::search as epmc;
use dr_sources::{hgnc, pmc_oa};

/// HGNC's answer for `symbol`.
pub fn hgnc(cache: &Cache, symbol: &str, body: &str) -> Result<(), CacheError> {
    let key = CacheKey::today(DbSource::Hgnc, hgnc::urls::fetch_symbol(symbol));
    cache.put(&key, body).map(|_| ())
}

/// One page of Europe PMC's answer to `query`, asked for with `cursor`.
pub fn search_page(cache: &Cache, query: &str, cursor: &str, body: &str) -> Result<(), CacheError> {
    let key = CacheKey::today(crate::search::source(), epmc::url(query, cursor));
    cache.put(&key, body).map(|_| ())
}

/// The store's listing for `pmcid`, verbatim.
pub fn listing(cache: &Cache, pmcid: &str, body: &str) -> Result<(), CacheError> {
    let key = CacheKey::today(pmc_oa::source(), pmc_oa::urls::listing(pmcid));
    cache.put(&key, body).map(|_| ())
}

/// One version of one article as PMC's open-access store holds it: its
/// listing, its metadata record, its XML and each of `files`.
pub fn paper(
    cache: &Cache,
    pmcid: &str,
    version: u32,
    metadata: &str,
    xml: &str,
    files: &[(&str, &[u8])],
) -> Result<(), CacheError> {
    let stem = format!("{pmcid}.{version}");
    let mut entries = format!(
        "<Contents><Key>{stem}/{stem}.xml</Key><Size>{}</Size></Contents>",
        xml.len()
    );
    for (name, bytes) in files {
        let name_xml = name.replace('&', "&amp;");
        entries.push_str(&format!(
            "<Contents><Key>{stem}/{name_xml}</Key><Size>{}</Size></Contents>",
            bytes.len()
        ));
        let key = CacheKey::today(
            pmc_oa::file_source(),
            pmc_oa::urls::file(pmcid, version, name),
        );
        cache.put(&key, &pmc_oa::cached_file_body(bytes))?;
    }
    listing(
        cache,
        pmcid,
        &format!("<ListBucketResult><IsTruncated>false</IsTruncated>{entries}</ListBucketResult>"),
    )?;
    let put = |name: String, body: &str| {
        let key = CacheKey::today(pmc_oa::source(), pmc_oa::urls::file(pmcid, version, &name));
        cache.put(&key, body).map(|_| ())
    };
    put(format!("{stem}.json"), metadata)?;
    put(format!("{stem}.xml"), xml)
}

/// One made-up paper and one made-up search. Example rows, not measurements:
/// no compound, value or citation here is real.
pub mod example {
    use crate::{Scope, Topic};
    use dr_sources::cache::{Cache, CacheError};

    pub const XML: &str = r#"<article xmlns:xlink="http://www.w3.org/1999/xlink">
    <front><article-meta><title-group><article-title>An example screen in GENE1 neurons</article-title></title-group>
    <abstract><p>Example abstract: compound A helped.</p></abstract></article-meta></front>
    <body>
    <sec><title>Results</title>
      <p>In GENE1-deficient neurons, Examplamine restored network activity to 64% of control.</p>
      <fig><label>Fig. 1</label><caption><p>Dose-response of Examplamine in GENE1 spheroids.</p></caption>
        <graphic xlink:href="fig1"/></fig>
      <fig><label>Fig. 2</label><caption><p>No image in the store.</p></caption><graphic xlink:href="fig2"/></fig>
      <fig><caption><p>Not an image.</p></caption><graphic xlink:href="fig3"/></fig>
      <fig><label>Fig. 4</label><caption><p>Names no file.</p></caption></fig>
      <table-wrap><label>Table 1</label><caption><p>Selected compounds.</p></caption>
        <table><thead><tr><th>Compound</th><th>Recovery</th></tr></thead>
        <tbody><tr><td>Examplamine</td><td>64</td></tr><tr><td>Placebol</td><td>3</td></tr></tbody></table>
        <table-wrap-foot><p>Percent of control.</p></table-wrap-foot></table-wrap>
      <table-wrap><graphic xlink:href="fig1"/></table-wrap>
      <table-wrap><label>Table 3</label><graphic xlink:href="gone"/></table-wrap>
    </sec>
    <sec><title>Supplementary</title>
      <supplementary-material><media xlink:href="screen.csv"><caption><p>Table S1</p></caption></media></supplementary-material>
      <supplementary-material><media xlink:href="book.xlsx"><caption><p>Table S2</p></caption></media></supplementary-material>
      <supplementary-material><media xlink:href="methods.pdf"><caption><p>Methods</p></caption></media></supplementary-material>
      <supplementary-material><media xlink:href="absent.csv"/></supplementary-material>
      <supplementary-material><media xlink:href="empty.csv"><caption><p>Table S3</p></caption></media></supplementary-material>
      <supplementary-material><media xlink:href="bad.xlsx"><caption><p>Table S4</p></caption></media></supplementary-material>
    </sec>
    </body></article>"#;

    pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\nexample";
    pub const SCREEN_CSV: &[u8] =
        b"Example library\n\nCatalog,Product Name,Recovery\nX1,Examplamine,0.64\nX2,Placebol,0.03\nX3,Examplamine,0.61\n";
    pub const WORKBOOK: &[u8] = include_bytes!("../../sources/tests/fixtures/ema_fixture.xlsx");
    pub const METADATA: &str = r#"{"pmcid":"PMC1","version":2,"pmid":101,"license_code":"CC BY","is_retracted":false,"is_manuscript":true}"#;

    pub const HGNC: &str = r#"{"response":{"numFound":1,"docs":[{"hgnc_id":"HGNC:1","symbol":"GENE1",
        "name":"example gene 1","prev_symbol":["OLD1"],"alias_symbol":["gene1",""]}]}}"#;

    pub fn seed_paper(cache: &Cache) {
        super::paper(
            cache,
            "PMC1",
            2,
            METADATA,
            XML,
            &[
                ("fig1.png", PNG),
                ("fig3.jpg", b"not an image"),
                ("screen.csv", SCREEN_CSV),
                ("book.xlsx", WORKBOOK),
                ("methods.pdf", b"%PDF"),
                ("empty.csv", b"only a header\n"),
                ("bad.xlsx", b"not a workbook"),
            ],
        )
        .unwrap();
    }

    pub fn topic() -> Topic {
        Topic {
            gene: "GENE1".into(),
            names: vec!["GENE1".into(), "OLD1".into(), "example gene 1".into()],
            disease: Some("GENE1 deficiency".into()),
            scope: Scope::TitleOrAbstract,
        }
    }

    pub fn record(id: &str, title: &str, pmcid: Option<&str>, open: bool) -> serde_json::Value {
        serde_json::json!({
            "id": id, "source": "MED", "pmid": id, "pmcid": pmcid, "title": title,
            "authorString": "Example A, Example B", "pubYear": "2021",
            "journalInfo": {"journal": {"title": "Journal of Examples"}},
            "abstractText": "Example abstract about gene1 and compound A.",
            "pubTypeList": {"pubType": ["Journal Article"]},
            "citedByCount": 7, "isOpenAccess": if open { "Y" } else { "N" },
            "inPMC": if pmcid.is_some() { "Y" } else { "N" }, "hasSuppl": "Y"
        })
    }

    pub fn page_body(hits: u64, next: &str, records: Vec<serde_json::Value>) -> String {
        serde_json::json!({"hitCount": hits, "nextCursorMark": next, "resultList": {"result": records}})
            .to_string()
    }

    /// HGNC's record, the one-page search that lists the paper, and the
    /// paper itself.
    pub fn seed_all(cache: &Cache) -> Result<(), CacheError> {
        super::hgnc(cache, "GENE1", HGNC)?;
        let found = vec![
            record(
                "101",
                "An example screen in GENE1 neurons",
                Some("PMC1"),
                true,
            ),
            record("102", "A GENE1 review with no PMC copy", None, false),
        ];
        super::search_page(cache, &topic().query(), "*", &page_body(2, "*", found))?;
        seed_paper(cache);
        Ok(())
    }
}
