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

/// `body` as today's answer from `index` to `url`.
pub fn index_answer(
    cache: &Cache,
    index: crate::Index,
    url: &str,
    body: &str,
) -> Result<(), CacheError> {
    let key = CacheKey::today(crate::search::source_of(index), url);
    cache.put(&key, body).map(|_| ())
}

/// `answer` as `reader`'s answer today to piece `index` of `page`, asked as
/// [`crate::read::ask`] asks it. A figure's image is read from the cache.
pub fn reading(
    fetcher: &dr_sources::Fetcher,
    reader: &dr_sources::reader::ReaderModel,
    topic: &crate::Topic,
    genes: &[String],
    page: &crate::PaperPage,
    index: usize,
    answer: &serde_json::Value,
) -> Result<(), dr_sources::anthropic::ModelError> {
    let today = chrono::Utc::now().date_naive();
    reading_on(fetcher, reader, topic, genes, page, index, answer, today)
}

/// [`reading`], as the answer given on `date`.
#[allow(clippy::too_many_arguments)]
pub fn reading_on(
    fetcher: &dr_sources::Fetcher,
    reader: &dr_sources::reader::ReaderModel,
    topic: &crate::Topic,
    genes: &[String],
    page: &crate::PaperPage,
    index: usize,
    answer: &serde_json::Value,
    date: chrono::NaiveDate,
) -> Result<(), dr_sources::anthropic::ModelError> {
    let piece = &page.pieces[index];
    let image = match &piece.content {
        crate::Content::Image { url, mime, .. } => {
            pmc_oa::file_as_of(fetcher, url, page.fetched_on).map(|f| (mime.clone(), f.bytes))
        }
        _ => None,
    };
    let shown = crate::read::message(topic, genes, page, piece);
    let instructions = crate::read::system();
    dr_sources::reader::cli::store_answer(
        fetcher,
        reader,
        &dr_sources::reader::cli::ToolQuestion {
            system: &instructions,
            schema: crate::read::schema(),
            user: &shown,
            image: image
                .as_ref()
                .map(|(mime, bytes)| dr_sources::reader::cli::QuestionImage { mime, bytes }),
        },
        crate::read::PURPOSE,
        answer,
        date,
    )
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

    /// What a run's survey reports when its readings name four made-up
    /// compounds: one emitted on the disease-model route, one drug lead whose
    /// label warns of the phenotype, one drug lead short of replication, and
    /// one name that is not a drug.
    pub fn literature_report() -> dr_core::disease_model::LiteratureReport {
        use dr_core::candidate::{RiskTier, SafetyFlag, SafetyVerdict};
        use dr_core::compound::{
            ApprovalPathway, CompoundAccession, CompoundRef, RegulatoryStatus,
        };
        use dr_core::disease_model::{
            CompoundMention, DiseaseModelBuilder, Effect, LiteratureReport, ModelResult,
            Replication,
        };
        let reader = "claude-code:example-model";
        let on: chrono::NaiveDate = "2026-12-09".parse().expect("a date");
        let replication = Replication::at_least(1).expect("one paper is a rule");
        let result = |paper: &str, effect: Effect, in_model: bool| ModelResult {
            paper: paper.into(),
            title: "An example paper".into(),
            pmid: None,
            pmcid: Some("PMC1".into()),
            paper_names_the_disease: true,
            piece: "Results text".into(),
            system: "GENE1-deficient neurons".into(),
            readout: "network activity".into(),
            effect,
            value: if in_model {
                "64%".into()
            } else {
                String::new()
            },
            checked: "quoted from the paper".into(),
            image_only: false,
            in_a_disease_model: in_model,
            tissue: Some(dr_core::tissue::Tissue::Brain),
            reader: reader.into(),
            fetched_on: on,
        };
        let drug = |name: &str, unii: &str| {
            CompoundRef::new(
                name,
                RegulatoryStatus::Approved {
                    pathway: ApprovalPathway::NewDrug,
                    application_number: "NDA000001".into(),
                    accession: CompoundAccession::unii(unii).expect("a UNII"),
                },
            )
        };
        let passed = || SafetyVerdict {
            risk: RiskTier::Low,
            flags: vec![SafetyFlag::informational("the label was read")],
            direction_check_passed: true,
            supporting: vec![],
        };
        let failed = SafetyVerdict {
            risk: RiskTier::High,
            flags: vec![SafetyFlag::hazard("boxed_warning names seizure")],
            direction_check_passed: false,
            supporting: vec![],
        };
        let tissues = vec!["Brain_Cortex".to_string()];
        let build = |compound, results, safety: Option<SafetyVerdict>, rule| {
            let b = DiseaseModelBuilder::new(compound, results, &tissues, rule);
            match safety {
                Some(v) => b.safety(v).assess(),
                None => b.assess(),
            }
        };
        let emitted = build(
            drug("Examplamine", "63CZ7GJN5I"),
            vec![
                result("PMID:101", Effect::Improved, true),
                result("PMID:103", Effect::NoEffect, false),
            ],
            Some(passed()),
            replication,
        )
        .expect("every slot is filled");
        let leads = vec![
            *build(
                drug("Hazardine", "786Z46389E"),
                vec![result("PMID:101", Effect::Improved, true)],
                Some(failed),
                replication,
            )
            .expect_err("the label warns"),
            *build(
                drug("Onepaperol", "9242ECW6R0"),
                vec![result("PMID:101", Effect::Improved, true)],
                Some(passed()),
                Replication::at_least(2).expect("two papers is a rule"),
            )
            .expect_err("one paper of two"),
            *build(
                CompoundRef::unresolved("Placebol"),
                vec![result("PMID:101", Effect::Improved, true)],
                None,
                replication,
            )
            .expect_err("not a drug"),
        ];
        LiteratureReport {
            survey: "gene1".into(),
            query: topic().query(),
            searched_on: on,
            papers_matching: 2,
            papers_listed: 2,
            papers_fetched: 1,
            papers_read: 1,
            not_fully_read: Vec::new(),
            replication,
            emitted: vec![emitted],
            leads,
            not_compounds: 1,
            also_named: vec![CompoundMention {
                compound: "Examplamine".into(),
                papers: vec!["PMID:101".into()],
            }],
            indexes: Vec::new(),
            pair_papers: 0,
            amounts: Vec::new(),
        }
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
